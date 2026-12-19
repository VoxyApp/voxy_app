use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use lib_media::engine::{
    AudioEngine, AudioPcmKind, CaptureSource, FramePool, Node, NodeId, NodeSpec, PcmFrame,
    PlaybackSink, PortSpec, ProcessCtx, SimClock, TopicId,
};
use lib_media::engine::{AudioRunner, RouteTable, Subscription};
use lib_protocol::{Identity, Slot, Ssrc};
use rustc_hash::FxHashMap;
use vibraudio::core::Channels;

enum BenchNode {
    Gain { factor: f32 },
    Mix,
}

impl Node<AudioPcmKind> for BenchNode {
    fn spec(&self) -> NodeSpec {
        match self {
            BenchNode::Gain { .. } => NodeSpec {
                name: "gain",
                inputs: &[PortSpec::PCM_PLAIN],
                output: Some(PortSpec::PCM_PLAIN),
                latency_frames: 0,
            },
            BenchNode::Mix => NodeSpec {
                name: "mix",
                inputs: &[PortSpec::PCM_PLAIN],
                output: Some(PortSpec::PCM_PLAIN),
                latency_frames: 0,
            },
        }
    }

    fn process(&mut self, _ctx: &ProcessCtx, inputs: &[PcmFrame], out: &mut [f32]) {
        match self {
            BenchNode::Gain { factor } => {
                if let Some(inp) = inputs.first() {
                    let n = out.len().min(inp.samples.len());
                    for i in 0..n {
                        out[i] = inp.samples[i] * *factor;
                    }
                }
            }
            BenchNode::Mix => {
                out.fill(0.0);
                for frame in inputs {
                    let n = out.len().min(frame.samples.len());
                    for i in 0..n {
                        out[i] += frame.samples[i];
                    }
                }
            }
        }
    }
}

fn bench_frame_pool(c: &mut Criterion) {
    let mut pool = FramePool::new(16, 960);

    c.bench_function("frame_pool/produce_clone_drop_960", |b| {
        b.iter(|| {
            let s1 = pool
                .produce(960, |buf| {
                    buf[0] = black_box(0.5);
                })
                .expect("slot free");
            let s2 = s1.clone();
            let s3 = s1.clone();
            black_box(&s2[0]);
            drop(s3);
            drop(s2);
            drop(s1);
        });
    });
}

fn bench_hot_tick(c: &mut Criterion) {
    const SR: u32 = 48_000;
    const FRAME_LEN: usize = 960;

    let mut engine: AudioEngine<BenchNode> = AudioEngine::builder()
        .sample_rate(SR)
        .frame_samples(FRAME_LEN)
        .pool_slots(16)
        .build();

    let n_gain = NodeId::from_u128(1);
    let t_gain = TopicId::from_u128(10);

    let mut draft = engine.draft();
    draft.add_node(n_gain, BenchNode::Gain { factor: 0.5 }, Some(t_gain));
    engine.apply_draft(draft).expect("draft ok");

    let mut cap = CaptureSource::new(
        engine.create_pool(),
        SR,
        Channels::Mono,
        Identity(Ssrc(1), Slot(0)),
    );
    let mut node_pool = engine.create_pool();
    let mut sink = PlaybackSink::new();
    let mut clock = SimClock::new(SR, FRAME_LEN);

    let input_pcm = [0.5f32; FRAME_LEN];
    let mut out_pcm = [0.0f32; FRAME_LEN];

    c.bench_function("hot_tick/capture_gain_playback_960", |b| {
        b.iter(|| {
            let (ts, seq) = clock.advance();
            let raw = cap.capture_slice(black_box(&input_pcm)).expect("cap frame");

            let ctx = ProcessCtx {
                sample_rate: SR,
                channels: Channels::Mono,
                timestamp: ts,
                seq,
                out_identity: Identity(Ssrc(2), Slot(0)),
            };

            let gained = {
                let gain = engine.node_mut(n_gain).expect("gain node");
                node_pool
                    .produce_frame(
                        FRAME_LEN,
                        ctx.sample_rate,
                        ctx.channels,
                        ctx.out_identity,
                        |out| gain.process(&ctx, &[raw], out),
                    )
                    .expect("gain frame")
            };

            sink.render(Some(&gained), black_box(&mut out_pcm));
        });
    });
}

fn bench_draft_validate_and_apply(c: &mut Criterion) {
    let mut engine: AudioEngine<BenchNode> = AudioEngine::builder().build();
    let mut prev_topic: Option<TopicId> = None;

    let mut init = engine.draft();
    for i in 1u128..=32 {
        let id = NodeId::from_u128(i);
        let topic = TopicId::from_u128(100 + i);
        init.add_node(id, BenchNode::Gain { factor: 0.9 }, Some(topic));
        if let Some(pt) = prev_topic {
            init.subscribe(id, pt);
        }
        prev_topic = Some(topic);
    }
    engine.apply_draft(init).expect("init 32-node chain");

    c.bench_function("draft/validate_32_nodes", |b| {
        b.iter(|| {
            let mut draft = engine.draft();
            let res = draft.validate();
            let _ = black_box(res);
        });
    });
}

fn bench_loop_node_960(c: &mut Criterion) {
    use lib_media::engine::{AudioPrepareCtx, AudioProcessCtx, LoopNode, Node};

    const SR: u32 = 48_000;
    const LEN: usize = 960;

    let mut input_pool = FramePool::new(2, LEN);
    let input = input_pool
        .produce_frame(LEN, SR, Channels::Mono, Identity(Ssrc(1), Slot(0)), |buf| {
            buf.fill(0.0)
        })
        .expect("input frame");

    let mut node = LoopNode::new(
        "set_960_indices",
        |_ctx: &AudioProcessCtx, inp: &[f32], out: &mut [f32], iter: usize| {
            out.copy_from_slice(inp);
            if iter < out.len() {
                out[iter] = 1.0;
            }
        },
        LEN,
    );

    node.prepare(&AudioPrepareCtx {
        sample_rate: SR,
        channels: Channels::Mono,
        frame_samples: LEN,
    });

    let mut out = vec![0.0f32; LEN];
    let ctx = AudioProcessCtx {
        sample_rate: SR,
        channels: Channels::Mono,
        timestamp: 0,
        seq: 0,
        out_identity: Identity(Ssrc(1), Slot(0)),
    };

    c.bench_function("loop_node/set_960_indices", |b| {
        b.iter(|| {
            node.process(
                black_box(&ctx),
                black_box(std::slice::from_ref(&input)),
                black_box(&mut out),
            );
        });
    });
}

/// Цена исполнения графа интерпретатором (текущий on-fly путь) на цепочке из K узлов `Gain`.
/// База для сравнения с compiled-планом (0008): вычитая `direct_loop`, получаем накладные
/// расходы раннера на узел (хеш-поиски, `Arc`-кадры, разрешение портов).
fn bench_runner_chain(c: &mut Criterion) {
    const FRAME: usize = 960;
    let mut group = c.benchmark_group("runner_chain_960");

    for &k in &[1usize, 8, 32, 128] {
        // ext -> g0 -> g1 -> ... -> g(k-1)
        let src = NodeId::from_u128(1);
        let t_src = TopicId::from_u128(10);
        let mut route = RouteTable::new();
        route.register_node_with_ports(src, Some(t_src), Some(PortSpec::PCM_PLAIN), &[]);

        let mut nodes: FxHashMap<NodeId, BenchNode> = FxHashMap::default();
        let mut prev_topic = t_src;
        for i in 0..k as u128 {
            let id = NodeId::from_u128(100 + i);
            let topic = TopicId::from_u128(1000 + i);
            route.register_node_with_ports(
                id,
                Some(topic),
                Some(PortSpec::PCM_PLAIN),
                &[PortSpec::PCM_PLAIN],
            );
            route.add_subscription(Subscription::audio(id, prev_topic));
            nodes.insert(id, BenchNode::Gain { factor: 0.999 });
            prev_topic = topic;
        }
        route.validate().expect("valid chain");

        let mut input_pool = FramePool::new(4, FRAME);
        let mut runner = AudioRunner::new(
            FramePool::new(k + 4, FRAME),
            48_000,
            Channels::Mono,
            FRAME,
            k + 4,
            4,
        );

        group.bench_function(format!("compiled/{k}"), |b| {
            b.iter(|| {
                let f = input_pool
                    .produce_frame(FRAME, 48_000, Channels::Mono, Identity::default(), |b| {
                        b.fill(0.5)
                    })
                    .expect("input pool");
                runner.tick(&route, &mut nodes, &[(t_src, f)]);
                black_box(runner.frame(&route, prev_topic));
            })
        });

        // Нижняя граница: те же K умножений на двух буферах без графа.
        let mut a = vec![0.5f32; FRAME];
        let mut bbuf = vec![0.0f32; FRAME];
        group.bench_function(format!("direct_loop/{k}"), |b| {
            b.iter(|| {
                // Вход обновляется каждую итерацию, как в интерпретируемом варианте; иначе
                // значения затухают до денормалей и замер уходит в десятки микросекунд.
                a.fill(0.5);
                for _ in 0..k {
                    for (o, x) in bbuf.iter_mut().zip(a.iter()) {
                        *o = *x * 0.999;
                    }
                    std::mem::swap(&mut a, &mut bbuf);
                }
                black_box(&a);
            })
        });
    }
    group.finish();
}

criterion_group!(
    benches,
    bench_frame_pool,
    bench_hot_tick,
    bench_draft_validate_and_apply,
    bench_loop_node_960,
    bench_runner_chain
);
criterion_main!(benches);
