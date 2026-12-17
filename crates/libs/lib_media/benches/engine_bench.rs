use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use lib_media::engine::{
    AudioEngine, AudioPcmKind, CaptureSource, FramePool, Node, NodeId, NodeSpec, PcmFrame,
    PlaybackSink, PortSpec, ProcessCtx, SimClock, TopicId,
};
use lib_protocol::{Identity, Slot, Ssrc};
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

criterion_group!(
    benches,
    bench_frame_pool,
    bench_hot_tick,
    bench_draft_validate_and_apply,
    bench_loop_node_960
);
criterion_main!(benches);
