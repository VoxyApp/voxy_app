//! Control-поточный фасад `MediaController` поверх `AudioEngine<ControllerNode>`.
//!
//! UI и приложение работают только со снимками [`SchemaSnapshot`] и [`StatsSnapshot`],
//! не получая прямого доступа к RT-графу.

pub mod devices;
pub mod effects;
pub mod presets;
pub mod test_session;

use std::sync::Arc;
use std::thread::JoinHandle;

use lib_protocol::Identity;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use vibraudio::DeviceInfo;
use vibraudio::core::Channels;

use crate::engine::{
    AudioEngine, EngineRt, NodeId, RunnerMetrics, SlotProfile, StreamHandle, TickStatsSnapshot,
    TopicId,
};
use crate::{Error, Result};

pub use devices::{AudioDeviceWatcher, DeviceEvent, DeviceSelector};
pub use effects::{ControllerNode, GoldenNode, ProbeNode, SanityNode};
pub use presets::{Expectations, Preset, SanityBounds, load_preset, save_preset_to_path};
pub use test_session::TestSession;

/// Конфигурация `MediaController`.
#[derive(Debug, Clone, Copy)]
pub struct MediaConfig {
    pub sample_rate: u32,
    pub frame_samples: usize,
    pub channels: Channels,
    pub pool_slots: usize,
    pub queue_capacity: usize,
    pub max_nodes: usize,
    pub with_metrics: bool,
}

impl Default for MediaConfig {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            frame_samples: crate::engine::DEFAULT_FRAME_SAMPLES,
            channels: Channels::Stereo,
            pool_slots: 16,
            queue_capacity: 64,
            max_nodes: 64,
            with_metrics: false,
        }
    }
}

/// Опции подписки на входящий поток.
#[derive(Debug, Clone, Copy)]
pub struct RxOptions {
    pub profile: SlotProfile,
}

impl Default for RxOptions {
    fn default() -> Self {
        Self {
            profile: SlotProfile::Voice,
        }
    }
}

/// Спецификация эффекта для вставки через [`MediaController::add_effect`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EffectSpec {
    Gain {
        level_db: f32,
    },
    HighPass {
        cutoff_hz: f32,
    },
    NoiseGate {
        threshold: f32,
        attack: f32,
        release: f32,
    },
    Limiter {
        threshold: f32,
    },
    Compressor {
        threshold: f32,
        ratio: f32,
        attack: f32,
        release: f32,
        makeup_gain: f32,
    },
}

/// Роль узла в сериализуемом дереве [`SchemaSnapshot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeRole {
    Source,
    Effect,
    Sink,
    Test,
}

/// Узел в снимке схемы для UI и интроспекции.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaNode {
    pub id: NodeId,
    pub name: String,
    pub role: NodeRole,
    pub input_topics: Vec<TopicId>,
    pub output_topic: Option<TopicId>,
    pub cost_last_ns: u64,
    pub cost_avg_ns: u64,
    pub cost_max_ns: u64,
    pub is_test: bool,
}

/// Направленное ребро (топик -> узел-подписчик) в снимке схемы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaEdge {
    pub src_topic: TopicId,
    pub dst_node: NodeId,
}

/// Сериализуемый снимок графа и метрик тика.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaSnapshot {
    pub nodes: Vec<SchemaNode>,
    pub edges: Vec<SchemaEdge>,
    pub tick: TickStatsSnapshot,
}

/// Агрегированная статистика для `MediaController::stats()`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatsSnapshot {
    pub tick: TickStatsSnapshot,
    pub nodes: Vec<SchemaNode>,
}

/// Контейнер RT-части для split-режима (используется в `loopback_controller`).
pub struct RtParts {
    pub rt: EngineRt<ControllerNode>,
    pub handle: Option<JoinHandle<()>>,
}

/// Control-поточный фасад управления аудиографом, устройствами и диагностикой.
pub struct MediaController {
    engine: AudioEngine<ControllerNode>,
    audio_devices: AudioDeviceWatcher,
    schema_tx: watch::Sender<SchemaSnapshot>,
    metrics: Option<Arc<RunnerMetrics>>,
    rt: Option<RtParts>,
}

impl MediaController {
    /// Собирает контроллер в неразделённом (single-owner) режиме.
    pub fn build(cfg: MediaConfig) -> Result<Self> {
        let engine = AudioEngine::builder()
            .sample_rate(cfg.sample_rate)
            .frame_samples(cfg.frame_samples)
            .channels(cfg.channels)
            .pool_slots(cfg.pool_slots)
            .build();

        let metrics = cfg
            .with_metrics
            .then(|| Arc::new(RunnerMetrics::new(cfg.max_nodes)));
        let audio_devices = AudioDeviceWatcher::new();
        let (schema_tx, _rx) = watch::channel(SchemaSnapshot::default());

        Ok(Self {
            engine,
            audio_devices,
            schema_tx,
            metrics,
            rt: None,
        })
    }

    pub async fn input_audio_devices(&self) -> Result<Vec<DeviceInfo>> {
        self.audio_devices.input_devices().await
    }

    pub async fn output_audio_devices(&self) -> Result<Vec<DeviceInfo>> {
        self.audio_devices.output_devices().await
    }

    pub fn metrics(&self) -> Option<Arc<RunnerMetrics>> {
        self.metrics.clone()
    }

    pub fn rt_mut(&mut self) -> Option<&mut RtParts> {
        self.rt.as_mut()
    }

    pub fn audio_devices(&self) -> &AudioDeviceWatcher {
        &self.audio_devices
    }

    pub fn schema_updates(&self) -> watch::Receiver<SchemaSnapshot> {
        self.schema_tx.subscribe()
    }

    pub fn schema(&self) -> SchemaSnapshot {
        self.schema_tx.borrow().clone()
    }

    pub fn stats(&self) -> StatsSnapshot {
        let snap = self.schema();
        StatsSnapshot {
            tick: snap.tick,
            nodes: snap.nodes,
        }
    }

    /// Подписывает новый входной поток: создаёт `Passthrough`-узел и новый топик.
    pub fn subscribe(&mut self, id: Identity, opts: RxOptions) -> Result<StreamHandle> {
        let node_id = NodeId::new_v4();
        let topic = TopicId::new_v4();

        let mut draft = self.engine.draft();
        draft
            .add_node(node_id, ControllerNode::Passthrough, Some(topic))
            .set_identity(node_id, id);

        self.engine.apply_draft(draft)?;
        self.publish_schema();

        Ok(StreamHandle {
            topic,
            identity: id,
            profile: opts.profile,
        })
    }

    /// Отписывает поток: удаляет узел-владелец топика и собирает мусор.
    pub fn unsubscribe(&mut self, h: StreamHandle) -> Result<()> {
        let owner = self.engine.with_route(|route| {
            route
                .topic_of
                .iter()
                .find_map(|(&nid, &tp)| (tp == h.topic).then_some(nid))
        });

        let Some(node_id) = owner else {
            return Err(Error::Controller(format!(
                "unsubscribe: unknown topic {}",
                h.topic
            )));
        };

        let mut draft = self.engine.draft();
        draft.remove_node(node_id);
        self.engine.apply_draft(draft)?;
        let _ = self.engine.collect_garbage();
        self.publish_schema();
        Ok(())
    }

    /// Вставляет эффект после `after` одним атомарным `draft + apply_draft`.
    /// Не-тест подписчики переподписываются на новый топик эффекта; тест-узлы остаются на старом (Tap).
    pub fn add_effect(&mut self, after: NodeId, effect: EffectSpec) -> Result<NodeId> {
        let (out_topic, downstream_non_test) = self.engine.with_route(|route| {
            let Some(&tb) = route.topic_of.get(&after) else {
                return (None, Vec::new());
            };
            let subs = route
                .topics
                .get(&tb)
                .map(|list| list.iter().map(|s| s.subscriber).collect::<Vec<_>>())
                .unwrap_or_default();
            (Some(tb), subs)
        });

        let Some(tb) = out_topic else {
            return Err(Error::Controller(format!(
                "add_effect: node {after} has no output topic"
            )));
        };

        let e_id = NodeId::new_v4();
        let te_new = TopicId::new_v4();
        let node = ControllerNode::from_effect_spec(effect);

        let mut draft = self.engine.draft();
        draft.add_node(e_id, node, Some(te_new)).subscribe(e_id, tb);

        for sub in downstream_non_test {
            if sub == e_id {
                continue;
            }
            draft.unsubscribe(sub, tb).subscribe(sub, te_new);
        }

        self.engine.apply_draft(draft)?;
        self.publish_schema();
        Ok(e_id)
    }

    /// Удаляет узел с bypass: переподписывает его downstream-потребителей на upstream-топик.
    pub fn remove_node(&mut self, id: NodeId) -> Result<()> {
        let (upstream, removed_topic, downstream) = self.engine.with_route(|route| {
            let up = route.subs_of.get(&id).and_then(|v| v.first().copied());
            let out_tp = route.topic_of.get(&id).copied();
            let down = out_tp
                .and_then(|tp| route.topics.get(&tp))
                .map(|list| list.iter().map(|s| s.subscriber).collect::<Vec<_>>())
                .unwrap_or_default();
            (up, out_tp, down)
        });

        let mut draft = self.engine.draft();
        if let Some(tp) = removed_topic {
            for &d in &downstream {
                draft.unsubscribe(d, tp);
            }
        }
        draft.remove_node(id);
        if let Some(u) = upstream {
            for d in downstream {
                draft.subscribe(d, u);
            }
        }
        self.engine.apply_draft(draft)?;
        let _ = self.engine.collect_garbage();
        self.publish_schema();
        Ok(())
    }

    /// Подключает диагностический пресет Tap-веткой (не модифицируя основной граф).
    pub fn attach_test(&mut self, preset_name: &str) -> Result<TestSession> {
        let preset = load_preset(preset_name)?;
        preset.expectations.check()?;
        TestSession::attach(&mut self.engine, preset)
    }

    fn publish_schema(&self) {
        let tick = self
            .metrics
            .as_ref()
            .map(|m| m.snapshot())
            .unwrap_or_default();

        let (nodes, edges) = self.engine.with_route(|route| {
            let mut nodes = Vec::with_capacity(route.subs_of.len());
            let mut edges = Vec::new();

            for (&id, in_topics) in &route.subs_of {
                let output_topic = route.topic_of.get(&id).copied();
                let cost = tick.per_node.iter().find(|c| c.node_id == id);

                for &src_topic in in_topics {
                    edges.push(SchemaEdge {
                        src_topic,
                        dst_node: id,
                    });
                }

                nodes.push(SchemaNode {
                    id,
                    name: format!("{id}"),
                    role: NodeRole::Effect,
                    input_topics: in_topics.clone(),
                    output_topic,
                    cost_last_ns: cost.map_or(0, |c| c.last_ns),
                    cost_avg_ns: cost.map_or(0, |c| c.avg_ns()),
                    cost_max_ns: cost.map_or(0, |c| c.max_ns),
                    is_test: false,
                });
            }
            (nodes, edges)
        });

        let snapshot = SchemaSnapshot { nodes, edges, tick };
        self.schema_tx.send_if_modified(|cur| {
            if *cur == snapshot {
                false
            } else {
                *cur = snapshot;
                true
            }
        });
    }
}
