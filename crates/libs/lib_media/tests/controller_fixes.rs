//! Регрессы к ревью `MediaController`: атомарность правок, честные тестовые сессии,
//! валидация схемы до побочных эффектов.

use std::path::PathBuf;
use std::sync::Once;
use std::time::{Duration, Instant};

use lib_media::controller::{
    ControllerNode, DeviceSelector, EffectSpec, Expectations, GraphEdgeSpec, GraphNodeSpec,
    GraphSchema, MediaConfig, MediaController, NodeKindSpec, NodeRole, Preset, SanityBounds,
    SchemaNode, SchemaSnapshot, save_preset_to_path,
};
use lib_media::engine::{NodeId, NodePort, TopicId};
use lib_utils::test::target_test;

fn presets_dir() -> PathBuf {
    static INIT: Once = Once::new();
    let dir = std::env::temp_dir().join("voxy_controller_fixes_presets");
    INIT.call_once(|| {
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: выставляется один раз до первого чтения в этом процессе тестов.
        unsafe { std::env::set_var("VOXY_PRESETS_DIR", &dir) };
    });
    dir
}

fn tap_preset(topic: TopicId) -> Preset {
    Preset {
        diff: SchemaSnapshot {
            nodes: vec![SchemaNode {
                id: NodeId::new_v4(),
                name: "sanity".into(),
                role: NodeRole::Test,
                input_topics: vec![topic],
                output_topic: None,
                cost_last_ns: 0,
                cost_avg_ns: 0,
                cost_max_ns: 0,
                is_test: true,
            }],
            edges: vec![],
            tick: Default::default(),
        },
        expectations: Expectations {
            sanity_bounds: SanityBounds {
                max_abs_sample: 1.5,
                max_rms_jump: 0.0,
                check_monotonic_ts: true,
            },
            ..Default::default()
        },
    }
}

#[target_test]
fn attach_test_rejects_presets_that_tap_unknown_topics() {
    let dir = presets_dir();
    save_preset_to_path(&tap_preset(TopicId::new_v4()), &dir.join("foreign.msgpack")).unwrap();

    let mut c = MediaController::new(MediaConfig::default()).unwrap();
    c.add_node(NodeKindSpec::Passthrough).unwrap();
    let before = c.commit_count();
    let err = c
        .attach_test("foreign")
        .err()
        .expect("должна быть ошибка, а не молчаливый Ok");
    assert!(err.to_string().contains("unknown topic"), "{err}");
    assert_eq!(c.commit_count(), before, "граф не должен меняться");
    assert!(c.schema().nodes.iter().all(|n| !n.is_test));
    c.stop();
}

#[target_test]
fn attach_and_detach_test_are_visible_in_the_schema() {
    let dir = presets_dir();
    let mut c = MediaController::new(MediaConfig::default()).unwrap();
    let src = c.add_node(NodeKindSpec::Passthrough).unwrap();
    let topic = c.output_topic_of(src).unwrap();
    save_preset_to_path(&tap_preset(topic), &dir.join("live.msgpack")).unwrap();

    let session = c.attach_test("live").unwrap();
    assert_eq!(session.attached_nodes().len(), 1);
    let snap = c.schema();
    let test_node = snap
        .nodes
        .iter()
        .find(|n| n.is_test)
        .expect("тестовый узел виден в схеме");
    assert_eq!(test_node.role, NodeRole::Test);
    assert_eq!(snap.nodes.len(), 2);

    c.detach_test(session).unwrap();
    assert_eq!(c.schema().nodes.len(), 1);
    assert!(c.schema().nodes.iter().all(|n| !n.is_test));
    c.stop();
}

#[target_test]
fn insert_between_is_a_single_atomic_commit() {
    let mut c = MediaController::new(MediaConfig::default()).unwrap();
    let a = c.add_node(NodeKindSpec::Passthrough).unwrap();
    let b = c.add_node(NodeKindSpec::Passthrough).unwrap();
    let mid = c
        .add_node(NodeKindSpec::Effect(EffectSpec::Gain { level_db: -6.0 }))
        .unwrap();
    c.connect(a, b).unwrap();

    let before = c.commit_count();
    c.insert_between(a, b, mid).unwrap();
    assert_eq!(
        c.commit_count() - before,
        1,
        "RT не должен видеть промежуточное состояние"
    );

    let schema = c.export_schema();
    let has = |f: NodeId, t: NodeId| {
        schema
            .edges
            .contains(&GraphEdgeSpec::new(NodePort::new(f), NodePort::new(t)))
    };
    assert!(has(a, mid) && has(mid, b));
    assert!(!has(a, b));
    c.stop();
}

#[target_test]
fn apply_schema_rejects_invalid_targets_before_any_side_effect() {
    let mut c = MediaController::new(MediaConfig::default()).unwrap();
    let a = NodeId::new_v4();
    let spk = NodeId::new_v4();
    let ghost = NodeId::new_v4();
    let before_commits = c.commit_count();
    let before_schema = c.schema();

    let cases = [
        (
            "edge to a node that is not in the schema",
            GraphSchema {
                nodes: vec![GraphNodeSpec {
                    id: a,
                    spec: NodeKindSpec::Passthrough,
                }],
                edges: vec![GraphEdgeSpec::new(NodePort::new(a), NodePort::new(ghost))],
            },
            "not in schema",
        ),
        (
            "duplicate ids",
            GraphSchema {
                nodes: vec![
                    GraphNodeSpec {
                        id: a,
                        spec: NodeKindSpec::Passthrough,
                    },
                    GraphNodeSpec {
                        id: a,
                        spec: NodeKindSpec::Mixer,
                    },
                ],
                edges: vec![],
            },
            "duplicate",
        ),
        (
            // Устройство не открывается: проверка срабатывает раньше, чем `Speakers::start`.
            "edge out of speakers",
            GraphSchema {
                nodes: vec![
                    GraphNodeSpec {
                        id: spk,
                        spec: NodeKindSpec::Speakers(DeviceSelector::Default),
                    },
                    GraphNodeSpec {
                        id: a,
                        spec: NodeKindSpec::Passthrough,
                    },
                ],
                edges: vec![GraphEdgeSpec::new(NodePort::new(spk), NodePort::new(a))],
            },
            "has no output",
        ),
    ];
    for (name, schema, expect) in cases {
        let err = c
            .apply_schema(&schema)
            .err()
            .unwrap_or_else(|| panic!("{name}: ожидалась ошибка"));
        assert!(err.to_string().contains(expect), "{name}: {err}");
    }
    assert_eq!(c.commit_count(), before_commits);
    assert_eq!(c.schema(), before_schema);
    c.stop();
}

#[target_test]
fn apply_schema_roundtrip_without_devices() {
    let mut c = MediaController::new(MediaConfig::default()).unwrap();
    let (a, g, b) = (NodeId::new_v4(), NodeId::new_v4(), NodeId::new_v4());
    let schema = GraphSchema {
        nodes: vec![
            GraphNodeSpec {
                id: a,
                spec: NodeKindSpec::Passthrough,
            },
            GraphNodeSpec {
                id: g,
                spec: NodeKindSpec::Effect(EffectSpec::Gain { level_db: -3.0 }),
            },
            GraphNodeSpec {
                id: b,
                spec: NodeKindSpec::Passthrough,
            },
        ],
        edges: vec![
            GraphEdgeSpec::new(NodePort::new(a), NodePort::new(g)),
            GraphEdgeSpec::new(NodePort::new(g), NodePort::new(b)),
        ],
    };
    c.apply_schema(&schema).unwrap();
    assert_eq!(c.schema().nodes.len(), 3);
    assert_eq!(c.schema().edges.len(), 2);

    let exported = c.export_schema();
    assert_eq!(exported.nodes.len(), 3);
    assert_eq!(exported.edges.len(), 2);

    // Перестройка: убрать gain, соединить напрямую.
    let direct = GraphSchema {
        nodes: vec![
            GraphNodeSpec {
                id: a,
                spec: NodeKindSpec::Passthrough,
            },
            GraphNodeSpec {
                id: b,
                spec: NodeKindSpec::Passthrough,
            },
        ],
        edges: vec![GraphEdgeSpec::new(NodePort::new(a), NodePort::new(b))],
    };
    c.apply_schema(&direct).unwrap();
    assert_eq!(c.schema().nodes.len(), 2);
    assert_eq!(c.schema().edges.len(), 1);
    c.stop();
}

#[target_test]
fn rt_worker_really_ticks_the_live_graph() {
    let mut c = MediaController::new(MediaConfig::default()).unwrap();
    let tone = NodeId::new_v4();
    let gain = c
        .add_node(NodeKindSpec::Effect(EffectSpec::Gain { level_db: -6.0 }))
        .unwrap();
    let topic = TopicId::new_v4();
    c.edit_batch(|d| {
        d.add_node(
            tone,
            ControllerNode::ToneGen {
                freq_hz: 440.0,
                amplitude: 0.5,
                phase: 0.0,
                sample_rate: 48_000.0,
            },
            Some(topic),
        );
    })
    .unwrap();
    c.connect(tone, gain).unwrap();

    let metrics = c.metrics().expect("metrics enabled by default");
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let snap = metrics.snapshot();
        let gain_calls = snap
            .per_node
            .iter()
            .find(|n| n.node_id == gain)
            .map_or(0, |n| n.calls);
        if snap.ticks > 3 && gain_calls > 3 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "RT-воркер не тикает граф: {snap:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    c.stop();
}
