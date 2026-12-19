use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use lib_media::controller::{
    ControllerNode, EffectSpec, Expectations, MediaConfig, MediaController, NodeRole, Preset,
    RxOptions, SanityBounds, SanityNode, SchemaNode, SchemaSnapshot,
};
use lib_media::engine::{
    AudioPcmKind, AudioProcessCtx, AudioRunner, FramePool, Node, NodeId, PortSpec, RouteTable,
    RunnerMetrics, Subscription, TopicId,
};
use lib_protocol::{Identity, Slot, Ssrc};
use lib_utils::alloc::tracker::{CountingAllocator, measure_allocs};
use rustc_hash::FxHashMap;
use vibraudio::core::Channels;

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

#[test]
fn build_without_devices() {
    let controller = MediaController::build(MediaConfig::default()).expect("build must succeed");
    assert!(controller.schema().nodes.is_empty());
}

#[test]
fn subscribe_unsubscribe_roundtrip() {
    let mut controller = MediaController::build(MediaConfig::default()).unwrap();
    let rx = controller.schema_updates();

    let h = controller
        .subscribe(Identity(Ssrc(1), Slot(0)), RxOptions::default())
        .expect("subscribe ok");
    assert!(
        rx.borrow()
            .nodes
            .iter()
            .any(|n| n.output_topic == Some(h.topic))
    );

    controller.unsubscribe(h).expect("unsubscribe ok");
    assert!(controller.schema().nodes.is_empty());
}

#[test]
fn add_effect_inserts_and_rewires() {
    let mut controller = MediaController::build(MediaConfig::default()).unwrap();
    let h = controller
        .subscribe(Identity(Ssrc(1), Slot(0)), RxOptions::default())
        .unwrap();
    let src_id = controller
        .schema()
        .nodes
        .iter()
        .find(|n| n.output_topic == Some(h.topic))
        .unwrap()
        .id;

    let e1 = controller
        .add_effect(src_id, EffectSpec::HighPass { cutoff_hz: 100.0 })
        .expect("add_effect ok");
    let e2 = controller
        .add_effect(src_id, EffectSpec::Gain { level_db: -3.0 })
        .expect("insert second effect ok");

    let snap = controller.schema();
    let e1_node = snap.nodes.iter().find(|n| n.id == e1).unwrap();
    let e2_node = snap.nodes.iter().find(|n| n.id == e2).unwrap();
    assert_eq!(e1_node.input_topics, vec![e2_node.output_topic.unwrap()]);
}

#[test]
fn remove_node_bypass() {
    let mut controller = MediaController::build(MediaConfig::default()).unwrap();
    let h = controller
        .subscribe(Identity(Ssrc(1), Slot(0)), RxOptions::default())
        .unwrap();
    let src_id = controller
        .schema()
        .nodes
        .iter()
        .find(|n| n.output_topic == Some(h.topic))
        .unwrap()
        .id;

    let e1 = controller
        .add_effect(src_id, EffectSpec::HighPass { cutoff_hz: 100.0 })
        .unwrap();
    let e2 = controller
        .add_effect(e1, EffectSpec::Limiter { threshold: 0.9 })
        .unwrap();

    controller.remove_node(e1).expect("remove_node ok");

    let snap = controller.schema();
    assert!(!snap.nodes.iter().any(|n| n.id == e1));
    let e2_node = snap.nodes.iter().find(|n| n.id == e2).unwrap();
    assert_eq!(e2_node.input_topics, vec![h.topic]);
}

#[test]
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

#[test]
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

#[test]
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
