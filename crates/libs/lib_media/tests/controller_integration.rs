use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use lib_media::controller::{
    ControllerNode, EffectSpec, Expectations, MediaConfig, MediaController, NodeKindSpec, NodeRole,
    Preset, SanityBounds, SanityNode, SchemaNode, SchemaSnapshot,
};
use lib_media::engine::{
    AudioPcmKind, AudioProcessCtx, AudioRunner, FramePool, Node, NodeId, ParamId, PortSpec,
    RouteTable, RunnerMetrics, Subscription, TopicId,
};
use lib_protocol::Identity;
use lib_utils::alloc::tracker::{CountingAllocator, measure_allocs};
use lib_utils::test::target_test;
use rustc_hash::FxHashMap;
use vibraudio::core::Channels;

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

#[target_test]
fn build_without_devices() {
    let mut controller = MediaController::new(MediaConfig::default()).expect("new must succeed");
    assert!(controller.schema().nodes.is_empty());
    controller.stop();
}

#[target_test]
fn add_connect_disconnect_remove_roundtrip() {
    let mut controller = MediaController::new(MediaConfig::default()).unwrap();
    let rx = controller.schema_updates();

    let src = controller
        .add_node(NodeKindSpec::Passthrough)
        .expect("add src ok");
    let gain = controller
        .add_node(NodeKindSpec::Effect(EffectSpec::Gain { level_db: -3.0 }))
        .expect("add gain ok");

    controller.connect(src, gain).expect("connect ok");
    assert_eq!(rx.borrow().nodes.len(), 2);
    assert_eq!(rx.borrow().edges.len(), 1);

    controller.disconnect(src, gain).expect("disconnect ok");
    assert!(rx.borrow().edges.is_empty());

    controller.remove_node(gain).expect("remove gain ok");
    controller.remove_node(src).expect("remove src ok");
    assert!(controller.schema().nodes.is_empty());
}

#[target_test]
fn insert_between_rewires_graph() {
    let mut controller = MediaController::new(MediaConfig::default()).unwrap();

    let src = controller.add_node(NodeKindSpec::Passthrough).unwrap();
    let e1 = controller
        .add_node(NodeKindSpec::Effect(EffectSpec::HighPass {
            cutoff_hz: 100.0,
        }))
        .unwrap();
    let e2 = controller
        .add_node(NodeKindSpec::Effect(EffectSpec::Gain { level_db: -3.0 }))
        .unwrap();

    controller.connect(src, e1).expect("connect src -> e1 ok");
    controller
        .insert_between(src, e1, e2)
        .expect("insert_between ok");

    let snap = controller.schema();
    let src_topic = controller.output_topic_of(src).unwrap();
    let e2_topic = controller.output_topic_of(e2).unwrap();

    let e1_node = snap.nodes.iter().find(|n| n.id == e1).unwrap();
    let e2_node = snap.nodes.iter().find(|n| n.id == e2).unwrap();
    assert_eq!(e2_node.input_topics, vec![src_topic]);
    assert_eq!(e1_node.input_topics, vec![e2_topic]);
}

#[target_test]
fn bypass_node_reconnects_downstream_to_upstream() {
    let mut controller = MediaController::new(MediaConfig::default()).unwrap();

    let src = controller.add_node(NodeKindSpec::Passthrough).unwrap();
    let e1 = controller
        .add_node(NodeKindSpec::Effect(EffectSpec::HighPass {
            cutoff_hz: 100.0,
        }))
        .unwrap();
    let e2 = controller
        .add_node(NodeKindSpec::Effect(EffectSpec::Limiter { threshold: 0.9 }))
        .unwrap();

    controller.connect(src, e1).unwrap();
    controller.connect(e1, e2).unwrap();

    controller.bypass_node(e1).expect("bypass_node ok");

    let snap = controller.schema();
    let src_topic = controller.output_topic_of(src).unwrap();
    assert!(!snap.nodes.iter().any(|n| n.id == e1));
    let e2_node = snap.nodes.iter().find(|n| n.id == e2).unwrap();
    assert_eq!(e2_node.input_topics, vec![src_topic]);
}

#[target_test]
fn edit_batch_and_set_param_work_atomically() {
    let mut controller = MediaController::new(MediaConfig::default()).unwrap();

    let n_src = NodeId::from_u128(1);
    let n_gain = NodeId::from_u128(2);
    let t_src = TopicId::from_u128(10);
    let t_gain = TopicId::from_u128(20);

    controller
        .edit_batch(|draft| {
            draft
                .add_node(n_src, ControllerNode::Passthrough, Some(t_src))
                .add_node(
                    n_gain,
                    ControllerNode::from_effect_spec(EffectSpec::Gain { level_db: 0.0 }),
                    Some(t_gain),
                )
                .subscribe(n_gain, t_src);
        })
        .expect("edit_batch ok");

    assert_eq!(controller.schema().nodes.len(), 2);
    controller
        .set_param(n_gain, ParamId(0), -6.0)
        .expect("set_param ok");
}

#[target_test]
fn hot_tick_zero_allocs_with_metrics() {
    const SR: u32 = 48_000;
    const FRAME_LEN: usize = 960;

    let mut route = RouteTable::new();
    let src = NodeId::from_u128(1);
    let t_src = TopicId::from_u128(10);
    route.register_node_with_ports(src, Some(t_src), Some(PortSpec::PCM_PLAIN), &[]);

    let mut prev_t = t_src;
    let mut nodes = FxHashMap::default();
    for i in 0..5u128 {
        let nid = NodeId::from_u128(100 + i);
        let tid = TopicId::from_u128(200 + i);
        route.register_node_with_ports(
            nid,
            Some(tid),
            Some(PortSpec::PCM_PLAIN),
            &[PortSpec::PCM_PLAIN],
        );
        route.add_subscription(Subscription::audio(nid, prev_t));
        nodes.insert(nid, ControllerNode::Passthrough);
        prev_t = tid;
    }
    route.validate().unwrap();

    let metrics = Arc::new(RunnerMetrics::new(16));
    let mut runner = AudioRunner::new(
        FramePool::new(8, FRAME_LEN),
        SR,
        Channels::Mono,
        FRAME_LEN,
        16,
        4,
    )
    .with_metrics(Arc::clone(&metrics));

    let mut input_pool = FramePool::new(2, FRAME_LEN);
    let frame = input_pool
        .produce_frame(FRAME_LEN, SR, Channels::Mono, Identity::default(), |b| {
            b.fill(0.25)
        })
        .unwrap();
    let ext = [(t_src, frame)];

    // Прогрев
    runner.tick(&route, &mut nodes, &ext);
    metrics.reset_counters();

    let (count, bytes) = measure_allocs(|| {
        for _ in 0..200 {
            runner.tick(&route, &mut nodes, &ext);
        }
    });
    assert_eq!(
        (count, bytes),
        (0, 0),
        "tick with metrics must not allocate"
    );

    let snap = metrics.snapshot();
    assert_eq!(snap.ticks, 200);
    assert_eq!(snap.per_node.len(), 5);
    for c in &snap.per_node {
        assert_eq!(c.calls, 200);
        assert_eq!(c.avg_ns(), c.total_ns / c.calls);
    }
}

#[target_test]
fn sanity_counts_violations_not_panics() {
    let violations = Arc::new(AtomicU64::new(0));
    let mut node = ControllerNode::Sanity(SanityNode::new(Arc::clone(&violations), 1.0));
    let mut pool = FramePool::new(2, 16);
    let bad = pool
        .produce_frame(16, 48_000, Channels::Mono, Identity::default(), |b| {
            b.fill(0.0);
            b[3] = f32::NAN;
        })
        .unwrap();

    let ctx = AudioProcessCtx {
        sample_rate: 48_000,
        channels: Channels::Mono,
        timestamp: 0,
        seq: 0,
        out_identity: Identity::default(),
    };
    <ControllerNode as Node<AudioPcmKind>>::process(&mut node, &ctx, &[bad], &mut []);
    assert_eq!(violations.load(Ordering::Relaxed), 1);
}

#[target_test]
fn preset_msgpack_roundtrip() {
    let preset = Preset {
        diff: SchemaSnapshot {
            nodes: vec![SchemaNode {
                id: NodeId::from_u128(42),
                name: "sanity".into(),
                role: NodeRole::Test,
                input_topics: vec![TopicId::from_u128(7)],
                output_topic: None,
                cost_last_ns: 0,
                cost_avg_ns: 0,
                cost_max_ns: 0,
                is_test: true,
            }],
            edges: Vec::new(),
            tick: Default::default(),
        },
        expectations: Expectations {
            sanity_bounds: SanityBounds {
                max_abs_sample: 1.5,
                max_rms_jump: 0.5,
                check_monotonic_ts: true,
            },
            golden_values: Vec::new(),
            cost_budget_ns: Default::default(),
        },
    };

    let bytes = preset.to_msgpack().expect("encode msgpack");
    let decoded = Preset::from_msgpack(&bytes).expect("decode msgpack");
    assert_eq!(preset, decoded);
}
