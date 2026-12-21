use lib_media::engine::{
    AudioEngine, AudioPcmKind, CaptureSource, FramePool, Node, NodeId, NodeSpec, ParamId, PcmFrame,
    PlaybackSink, PortSpec, ProcessCtx, SchemaError, SimClock, TopicId,
};
use lib_protocol::{Identity, Slot, Ssrc};
use lib_utils::{
    alloc::tracker::{CountingAllocator, measure_allocs},
    test::target_test,
};
use vibraudio::core::Channels;

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

const PARAM_GAIN: ParamId = ParamId(0);

/// Статический enum узлов (без `Box<dyn Node>` и vtable).
enum TestAudioNode {
    Gain { factor: f32 },
    Mix { gain_a: f32, gain_b: f32 },
    EncryptedNetIn,
}

impl Node<AudioPcmKind> for TestAudioNode {
    fn spec(&self) -> NodeSpec {
        match self {
            TestAudioNode::Gain { .. } => NodeSpec {
                name: "gain",
                inputs: &[PortSpec::PCM_PLAIN],
                output: Some(PortSpec::PCM_PLAIN),
                latency_frames: 0,
            },
            TestAudioNode::Mix { .. } => NodeSpec {
                name: "mix",
                inputs: &[PortSpec::PCM_PLAIN],
                output: Some(PortSpec::PCM_PLAIN),
                latency_frames: 0,
            },
            TestAudioNode::EncryptedNetIn => NodeSpec {
                name: "net_in_enc",
                inputs: &[],
                output: Some(PortSpec::OPUS_ENCRYPTED),
                latency_frames: 0,
            },
        }
    }

    fn process(&mut self, _ctx: &ProcessCtx, inputs: &[PcmFrame], out: &mut [f32]) {
        match self {
            TestAudioNode::Gain { factor } => {
                let Some(inp) = inputs.first() else {
                    out.fill(0.0);
                    return;
                };
                let n = out.len().min(inp.samples.len());
                for i in 0..n {
                    out[i] = inp.samples[i] * *factor;
                }
                if n < out.len() {
                    out[n..].fill(0.0);
                }
            }
            TestAudioNode::Mix { gain_a, gain_b } => {
                out.fill(0.0);
                let gains = [*gain_a, *gain_b];
                for (idx, frame) in inputs.iter().enumerate() {
                    let g = gains.get(idx).copied().unwrap_or(1.0);
                    let n = out.len().min(frame.samples.len());
                    for i in 0..n {
                        out[i] += frame.samples[i] * g;
                    }
                }
                for s in out.iter_mut() {
                    *s = s.clamp(-1.0, 1.0);
                }
            }
            TestAudioNode::EncryptedNetIn => {
                out.fill(0.0);
            }
        }
    }

    fn set_param(&mut self, id: ParamId, value: f32) {
        if let TestAudioNode::Gain { factor } = self {
            if id == PARAM_GAIN {
                *factor = value;
            }
        }
    }
}

#[target_test]
fn end_to_end_capture_gain_mix_playback() {
    const SR: u32 = 48_000;
    const FRAME_LEN: usize = 4;

    let mut engine: AudioEngine<TestAudioNode> = AudioEngine::builder()
        .sample_rate(SR)
        .frame_samples(FRAME_LEN)
        .pool_slots(8)
        .build();

    let n_src_a = NodeId::from_u128(1);
    let n_src_b = NodeId::from_u128(2);
    let n_gain = NodeId::from_u128(3);
    let n_mix = NodeId::from_u128(4);

    let t_src_a = TopicId::from_u128(10);
    let t_src_b = TopicId::from_u128(20);
    let t_gain = TopicId::from_u128(30);
    let t_mix = TopicId::from_u128(40);

    let mut draft = engine.draft();
    draft
        .add_node(n_src_a, TestAudioNode::Gain { factor: 1.0 }, Some(t_src_a))
        .add_node(n_src_b, TestAudioNode::Gain { factor: 1.0 }, Some(t_src_b))
        .add_node(n_gain, TestAudioNode::Gain { factor: 0.5 }, Some(t_gain))
        .add_node(
            n_mix,
            TestAudioNode::Mix {
                gain_a: 1.0,
                gain_b: 1.0,
            },
            Some(t_mix),
        )
        .subscribe_created(n_gain, 0)
        .subscribe_created(n_mix, 2)
        .subscribe_created(n_mix, 1);

    let report = engine
        .apply_draft(draft)
        .expect("graph draft must apply cleanly");
    assert_eq!(report.created, 4);
    assert_eq!(report.skipped, 0);
    assert_eq!(engine.node_count(), 4);

    let is_ok = engine.with_route(|rt| {
        rt.exec_order.len() == 4 && rt.is_acyclic() && rt.topics.contains_key(&t_mix)
    });
    assert!(is_ok);

    let mut cap_a = CaptureSource::new(
        engine.create_pool(),
        SR,
        Channels::Mono,
        Identity(Ssrc(1), Slot(0)),
    );
    let mut cap_b = CaptureSource::new(
        engine.create_pool(),
        SR,
        Channels::Mono,
        Identity(Ssrc(2), Slot(0)),
    );
    let mut node_pool: FramePool = engine.create_pool();
    let mut sink = PlaybackSink::new();
    let mut clock = SimClock::new(SR, FRAME_LEN);

    let (ts, seq) = clock.advance();
    let frame_a = cap_a
        .capture_slice(&[0.8, 0.8, 0.8, 0.8])
        .expect("cap_a frame");
    let frame_b = cap_b
        .capture_slice(&[0.3, 0.9, -0.5, 0.0])
        .expect("cap_b frame");

    let ctx_gain = ProcessCtx {
        sample_rate: SR,
        channels: Channels::Mono,
        timestamp: ts,
        seq,
        out_identity: Identity(Ssrc(3), Slot(0)),
    };
    let gain_node = engine.node_mut(n_gain).expect("gain node exists");
    let gained = node_pool
        .produce_frame(
            FRAME_LEN,
            ctx_gain.sample_rate,
            ctx_gain.channels,
            ctx_gain.out_identity,
            |out| gain_node.process(&ctx_gain, &[frame_a], out),
        )
        .expect("gain frame");

    let ctx_mix = ProcessCtx {
        sample_rate: SR,
        channels: Channels::Mono,
        timestamp: ts,
        seq,
        out_identity: Identity(Ssrc(4), Slot(0)),
    };
    let mix_node = engine.node_mut(n_mix).expect("mix node exists");
    let mixed = node_pool
        .produce_frame(
            FRAME_LEN,
            ctx_mix.sample_rate,
            ctx_mix.channels,
            ctx_mix.out_identity,
            |out| mix_node.process(&ctx_mix, &[gained, frame_b], out),
        )
        .expect("mix frame");

    let mut out_buf = [0.0f32; FRAME_LEN];
    sink.render(Some(&mixed), &mut out_buf);
    assert!((out_buf[0] - 0.7).abs() < 1e-6);
    assert!((out_buf[1] - 1.0).abs() < 1e-6);
    assert!((out_buf[2] - (-0.1)).abs() < 1e-6);
    assert!((out_buf[3] - 0.4).abs() < 1e-6);
    assert_eq!(sink.rendered_frames(), 1);
    assert_eq!(sink.underruns(), 0);

    sink.render(None, &mut out_buf);
    assert_eq!(out_buf, [0.0; FRAME_LEN]);
    assert_eq!(sink.underruns(), 1);
}

#[target_test]
fn hot_tick_zero_allocs() {
    const SR: u32 = 48_000;
    const FRAME_LEN: usize = 960;

    let mut engine: AudioEngine<TestAudioNode> = AudioEngine::builder()
        .sample_rate(SR)
        .frame_samples(FRAME_LEN)
        .pool_slots(8)
        .build();

    let n_gain = NodeId::from_u128(1);
    let t_gain = TopicId::from_u128(10);

    let mut draft = engine.draft();
    draft.add_node(n_gain, TestAudioNode::Gain { factor: 0.5 }, Some(t_gain));
    engine.apply_draft(draft).expect("apply ok");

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

    let (count, bytes) = measure_allocs(|| {
        for _ in 0..200 {
            let (ts, seq) = clock.advance();
            let raw = cap
                .capture_slice(&input_pcm)
                .expect("pool must not exhaust");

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
                    .expect("node pool must not exhaust")
            };

            sink.render(Some(&gained), &mut out_pcm);
            assert!((out_pcm[0] - 0.25).abs() < 1e-6);
        }
    });

    assert_eq!((count, bytes), (0, 0), "hot tick must not allocate");
    assert_eq!(cap.exhausted_count(), 0);
    assert_eq!(node_pool.exhausted_count(), 0);
    assert_eq!(sink.rendered_frames(), 200);
    assert_eq!(sink.underruns(), 0);
}

#[target_test]
fn draft_cycle_rollback_and_subgraph_clear() {
    let mut engine: AudioEngine<TestAudioNode> = AudioEngine::builder().build();
    let a = NodeId::from_u128(1);
    let b = NodeId::from_u128(2);
    let c = NodeId::from_u128(3);
    let ta = TopicId::from_u128(10);
    let tb = TopicId::from_u128(20);
    let tc = TopicId::from_u128(30);

    let mut init = engine.draft();
    init.add_node(a, TestAudioNode::Gain { factor: 1.0 }, Some(ta))
        .add_node(b, TestAudioNode::Gain { factor: 1.0 }, Some(tb))
        .add_node(c, TestAudioNode::Gain { factor: 1.0 }, Some(tc))
        .subscribe(b, ta)
        .subscribe(c, tb);
    engine.apply_draft(init).expect("initial draft");

    engine.node_mut(b).unwrap().set_param(PARAM_GAIN, 0.25);

    let mut cycle = engine.draft();
    cycle.subscribe(a, tc);
    let errs = engine
        .apply_draft(cycle)
        .expect_err("cycle must be rejected");
    assert!(errs.contains(&SchemaError::CycleDetected));
    assert_eq!(engine.node_count(), 3);
    assert!(engine.route_snapshot().is_acyclic());

    let route = engine.route_snapshot();
    let dump = route.describe();
    assert!(dump.contains(&format!("NODE {a}")));
    assert!(dump.contains(&format!("SUB  {ta} -> {b}")));
    assert!(route.describe_dot().starts_with("digraph engine {"));

    let mut clear = engine.draft();
    clear.clear_subgraph(b);
    let report = engine.apply_draft(clear).expect("clear subgraph ok");
    assert_eq!(report.applied, 2);
    assert_eq!(engine.node_count(), 1);
    let after = engine.route_snapshot();
    assert!(after.topic_of.contains_key(&a));
    assert!(!after.topic_of.contains_key(&b));
    assert!(!after.topic_of.contains_key(&c));
}

#[target_test]
fn draft_rejects_encrypted_into_pcm_and_add_remove_same_node() {
    let mut engine: AudioEngine<TestAudioNode> = AudioEngine::builder().build();
    let working_node = NodeId::from_u128(1);
    let working_topic = TopicId::from_u128(10);

    let mut init = engine.draft();
    init.add_node(
        working_node,
        TestAudioNode::Gain { factor: 1.0 },
        Some(working_topic),
    );
    engine.apply_draft(init).expect("valid working draft");

    // 1. Зашифрованный Opus в PCM Mix должен отклониться, working остаётся целым
    let net_in = NodeId::from_u128(2);
    let mix = NodeId::from_u128(3);
    let t_enc = TopicId::from_u128(20);

    let mut bad_draft = engine.draft();
    bad_draft
        .add_node(net_in, TestAudioNode::EncryptedNetIn, Some(t_enc))
        .add_node(
            mix,
            TestAudioNode::Mix {
                gain_a: 1.0,
                gain_b: 1.0,
            },
            None,
        )
        .subscribe(mix, t_enc);

    let errs = engine
        .apply_draft(bad_draft)
        .expect_err("encrypted opus into pcm mix must fail");
    assert!(errs.contains(&SchemaError::IncompatiblePort {
        subscriber: mix,
        topic: t_enc,
        expected: PortSpec::PCM_PLAIN,
        actual: PortSpec::OPUS_ENCRYPTED,
    }));
    assert_eq!(engine.node_count(), 1);

    // 2. Добавление и удаление одного и того же узла в одном драфте не оставляет зомби-узлов
    let temp = NodeId::from_u128(99);
    let mut churn = engine.draft();
    churn
        .add_node(temp, TestAudioNode::Gain { factor: 1.0 }, None)
        .remove_node(temp);
    engine.apply_draft(churn).expect("add+remove draft ok");
    assert_eq!(engine.node_count(), 1);
    assert!(engine.node_mut(temp).is_none());
}
