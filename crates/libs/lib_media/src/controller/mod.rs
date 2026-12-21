//! Однородный графовый фасад `MediaController` поверх `AudioEngine<ControllerNode>`.
//!
//! Любой источник, процессор и приёмник добавляются через [`MediaController::add_node`]
//! и свободно соединяются через `connect` / `disconnect` / `insert_between` / `edit_batch`
//! или пересобираются целиком через [`MediaController::apply_schema`].

pub mod devices;
pub mod effects;
pub mod presets;
mod runtime;
pub mod test_session;

use std::sync::Arc;

use lib_protocol::{Identity, Slot, Ssrc};
use lib_utils::runtime::tokio::sync::watch;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use vibraudio::DeviceInfo;
use vibraudio::core::Channels;

use crate::audio::decoder::opus::OpusDecoderConfig;
use crate::audio::encoder::opus::OpusEncoder;
use crate::engine::nodes::{
    GlobalNetHandle, NetInNode, NetOutNode, net_in_channel, net_out_channel,
};
use crate::engine::spsc::Rx;
use crate::engine::{
    AudioEngine, AudioPcmKind, DraftGraph, NodeId, NodePort, ParamId, PortSpec, RunnerMetrics,
    RxConfig, TickStatsSnapshot, TopicId,
};
use crate::{Error, Result};

pub use devices::{AudioDeviceWatcher, DeviceEvent, DeviceSelector};
pub use effects::{ControllerNode, GoldenNode, ProbeNode, RingOut, SanityNode};
pub use presets::{Expectations, Preset, SanityBounds, load_preset, save_preset_to_path};
pub use test_session::TestSession;

use runtime::{
    DeviceGarbage, RtCmd, RtWorkerHandle, open_mic, open_speakers_ring, spawn_rt_worker,
};

/// Конфигурация `MediaController`.
#[derive(Debug, Clone, Copy)]
pub struct MediaConfig {
    pub sample_rate: u32,
    pub frame_samples: usize,
    pub channels: Channels,
    pub pool_slots: usize,
    pub queue_capacity: usize,
    pub max_nodes: usize,
    pub tick_ms: u64,
    pub with_metrics: bool,
}

impl MediaConfig {
    pub fn voice_default() -> Self {
        Self {
            sample_rate: 48_000,
            frame_samples: 960,
            channels: Channels::Mono,
            pool_slots: 16,
            queue_capacity: 64,
            max_nodes: 64,
            tick_ms: 20,
            with_metrics: true,
        }
    }
}

impl Default for MediaConfig {
    fn default() -> Self {
        Self::voice_default()
    }
}

/// Унифицированная спецификация любого узла графа (Source / Processor / Sink).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum NodeKindSpec {
    /// Источник: микрофон `vibraudio`.
    Mic(DeviceSelector),
    /// Приёмник: динамики `vibraudio` (обычный sink-узел в графе со сменным `RingOut`).
    Speakers(DeviceSelector),
    /// Сетевой источник (принимает пакеты из GlobalNet по Identity).
    NetIn { identity: Identity },
    /// Сетевой приёмник (кодирует и шлёт в GlobalNet по Identity).
    NetOut { identity: Identity },
    /// Процессор: один из встроенных эффектов.
    Effect(EffectSpec),
    /// Процессор: микшер с произвольным числом входов.
    Mixer,
    /// Процессор: проходной узел (удобно для Tap-точек и разветвлений).
    Passthrough,
}

/// Спецификация эффекта для `NodeKindSpec::Effect`.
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

/// Декларативное описание одного узла в [`GraphSchema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphNodeSpec {
    pub id: NodeId,
    pub spec: NodeKindSpec,
}

/// Декларативное описание направленного ребра `from -> to`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GraphEdgeSpec {
    pub from: NodePort,
    pub to: NodePort,
}

impl GraphEdgeSpec {
    pub fn new(from: impl Into<NodePort>, to: impl Into<NodePort>) -> Self {
        Self {
            from: from.into(),
            to: to.into(),
        }
    }
}

/// Полное декларативное описание графа: узлы + рёбра.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphSchema {
    pub nodes: Vec<GraphNodeSpec>,
    pub edges: Vec<GraphEdgeSpec>,
}

/// Роль узла в снимке [`SchemaSnapshot`].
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

/// Единый фасад управления всем звуковым графом приложения.
pub struct MediaController {
    cfg: MediaConfig,
    engine: AudioEngine<ControllerNode>,
    audio_devices: AudioDeviceWatcher,
    schema_tx: watch::Sender<SchemaSnapshot>,
    metrics: Option<Arc<RunnerMetrics>>,
    worker: Option<RtWorkerHandle>,
    /// Устройства, которые RT вернул на control (их `Drop` блокирует, поэтому не на RT).
    device_garbage: Rx<DeviceGarbage>,
    /// Сколько правок графа применено (одна атомарная правка = один коммит).
    commits: u64,
    roles: FxHashMap<NodeId, NodeRole>,
    specs: FxHashMap<NodeId, NodeKindSpec>,
    speaker_rings: FxHashMap<NodeId, RingOut>,
    next_ssrc: u32,
    net: Option<GlobalNetHandle>,
}

impl MediaController {
    /// Создаёт контроллер и поднимает внутренний RT-поток.
    pub fn new(cfg: MediaConfig) -> Result<Self> {
        let (engine, rt) = AudioEngine::builder()
            .sample_rate(cfg.sample_rate)
            .frame_samples(cfg.frame_samples)
            .channels(cfg.channels)
            .pool_slots(cfg.pool_slots)
            .build_split(cfg.queue_capacity, cfg.max_nodes);

        let metrics = cfg
            .with_metrics
            .then(|| Arc::new(RunnerMetrics::new(cfg.max_nodes)));
        let audio_devices = AudioDeviceWatcher::new();
        let (schema_tx, _rx) = watch::channel(SchemaSnapshot::default());

        let (worker, device_garbage) = spawn_rt_worker(
            rt,
            cfg.sample_rate,
            cfg.channels,
            cfg.frame_samples,
            cfg.pool_slots,
            metrics.clone(),
            cfg.tick_ms,
            cfg.queue_capacity,
        );

        Ok(Self {
            cfg,
            engine,
            audio_devices,
            schema_tx,
            metrics,
            worker: Some(worker),
            device_garbage,
            commits: 0,
            roles: FxHashMap::default(),
            specs: FxHashMap::default(),
            speaker_rings: FxHashMap::default(),
            next_ssrc: 1,
            net: None,
        })
    }

    pub fn set_global_net(&mut self, net: GlobalNetHandle) {
        self.net = Some(net);
    }

    pub fn stop(&mut self) {
        if let Some(mut w) = self.worker.take() {
            w.stop();
        }
        self.collect_garbage();
    }

    /// Освобождает всё, что RT вернул на control: узлы и маршруты движка и устройства.
    pub fn collect_garbage(&mut self) -> usize {
        let mut n = self.engine.collect_garbage();
        while let Some(g) = self.device_garbage.try_pop() {
            drop(g);
            n += 1;
        }
        n
    }

    /// Сколько правок графа применено. Атомарная операция (например, `insert_between`) — ровно
    /// один коммит: RT никогда не видит промежуточного состояния.
    pub fn commit_count(&self) -> u64 {
        self.commits
    }

    /// Применяет черновик одним коммитом и освобождает мусор. Схема публикуется вызывающим —
    /// после обновления собственных метаданных (`roles`, `specs`).
    fn commit(&mut self, draft: DraftGraph<AudioPcmKind, ControllerNode>) -> Result<()> {
        self.engine.apply_draft(draft)?;
        self.commits += 1;
        self.collect_garbage();
        Ok(())
    }

    fn alloc_identity(&mut self) -> Identity {
        let ssrc = self.next_ssrc;
        self.next_ssrc = self.next_ssrc.wrapping_add(1);
        Identity(Ssrc(ssrc), Slot(0))
    }

    fn block_frames(&self) -> usize {
        (self.cfg.frame_samples / self.cfg.channels.as_usize().max(1)).max(1)
    }

    /// Атомарно применяет пакет правок над `DraftGraph` одним `apply_draft`.
    pub fn edit_batch<F>(&mut self, f: F) -> Result<()>
    where
        F: FnOnce(&mut DraftGraph<AudioPcmKind, ControllerNode>),
    {
        let mut draft = self.engine.draft();
        f(&mut draft);
        self.commit(draft)?;
        self.publish_schema();
        Ok(())
    }

    /// Меняет параметр узла на лету через lock-free SPSC-очередь.
    pub fn set_param(&mut self, node_id: NodeId, param_id: ParamId, value: f32) -> Result<()> {
        let w = self
            .worker
            .as_mut()
            .ok_or_else(|| Error::Controller("RT worker is stopped".into()))?;
        w.param_tx
            .try_set(node_id, param_id, value)
            .map_err(|_| Error::Controller("param queue is full".into()))
    }

    /// Универсально добавляет любой узел в граф (источник, эффект, микшер, динамики).
    pub fn add_node(&mut self, spec: NodeKindSpec) -> Result<NodeId> {
        let node_id = NodeId::new_v4();

        match &spec {
            NodeKindSpec::Mic(selector) => {
                let topic = TopicId::new_v4();
                let id = self.alloc_identity();
                let mic = open_mic(
                    node_id,
                    topic,
                    selector,
                    self.cfg.sample_rate,
                    self.cfg.channels,
                    self.block_frames(),
                    self.cfg.pool_slots,
                    self.cfg.frame_samples,
                    id,
                )?;
                let mut draft = self.engine.draft();
                draft
                    .add_external_source(node_id, topic, PortSpec::PCM_PLAIN)
                    .set_identity(node_id, id);
                self.commit(draft)?;
                if let Some(w) = &self.worker {
                    w.send(RtCmd::AddMic(mic))?;
                }
                self.roles.insert(node_id, NodeRole::Source);
            }
            NodeKindSpec::Speakers(selector) => {
                let (tx, dev) = open_speakers_ring(
                    node_id,
                    selector,
                    self.cfg.sample_rate,
                    self.cfg.channels,
                    self.block_frames(),
                )?;
                let ring = RingOut::new();
                ring.swap(Some(tx));
                let mut draft = self.engine.draft();
                draft.add_node(node_id, ControllerNode::speakers_sink(ring.clone()), None);
                self.commit(draft)?;
                if let Some(w) = &self.worker {
                    w.send(RtCmd::SetSpeakersDevice(dev))?;
                }
                self.speaker_rings.insert(node_id, ring);
                self.roles.insert(node_id, NodeRole::Sink);
            }

            NodeKindSpec::NetIn { identity } => {
                let tp = TopicId::new_v4();
                let (tx, rx) = net_in_channel(64);
                if let Some(net) = &self.net {
                    net.register_in(*identity, tx);
                }
                let node = NetInNode::new(
                    *identity,
                    rx,
                    &OpusDecoderConfig::mono_48khz(),
                    RxConfig::default(),
                )?;
                let mut draft = self.engine.draft();
                draft.add_node(node_id, ControllerNode::NetIn(node), Some(tp));
                self.commit(draft)?;
                self.roles.insert(node_id, NodeRole::Source);
            }
            NodeKindSpec::NetOut { identity } => {
                let (tx, rx) = net_out_channel(64);
                if let Some(net) = &self.net {
                    net.register_out(*identity, rx);
                }
                let node = NetOutNode::new(
                    *identity,
                    tx,
                    OpusEncoder::voice_optimized()?,
                    self.cfg.channels,
                );
                let mut draft = self.engine.draft();
                draft.add_node(node_id, ControllerNode::NetOut(node), None);
                self.commit(draft)?;
                self.roles.insert(node_id, NodeRole::Sink);
            }
            NodeKindSpec::Effect(effect) => {
                let out_topic = TopicId::new_v4();
                let node = ControllerNode::from_effect_spec(effect.clone());
                let mut draft = self.engine.draft();
                draft.add_node(node_id, node, Some(out_topic));
                self.commit(draft)?;
                self.roles.insert(node_id, NodeRole::Effect);
            }
            NodeKindSpec::Mixer => {
                let out_topic = TopicId::new_v4();
                let node = ControllerNode::Mix {
                    gains: FxHashMap::default(),
                };
                let mut draft = self.engine.draft();
                draft.add_node(node_id, node, Some(out_topic));
                self.commit(draft)?;
                self.roles.insert(node_id, NodeRole::Effect);
            }
            NodeKindSpec::Passthrough => {
                let out_topic = TopicId::new_v4();
                let mut draft = self.engine.draft();
                draft.add_node(node_id, ControllerNode::Passthrough, Some(out_topic));
                self.commit(draft)?;
                self.roles.insert(node_id, NodeRole::Effect);
            }
        }

        self.specs.insert(node_id, spec);
        self.publish_schema();
        Ok(node_id)
    }

    /// Переконфигурирует узел: для `Speakers` подменяет `Producer<f32>` в `RingOut`
    /// без перестройки графа и разрыва рёбер.
    pub fn reconfigure_node(&mut self, node_id: NodeId, new_spec: NodeKindSpec) -> Result<()> {
        match &new_spec {
            NodeKindSpec::Mic(selector) => {
                let topic = self.output_topic_of(node_id).ok_or_else(|| {
                    Error::Controller(format!("reconfigure_node: unknown mic {node_id}"))
                })?;
                let new_mic = open_mic(
                    node_id,
                    topic,
                    selector,
                    self.cfg.sample_rate,
                    self.cfg.channels,
                    self.block_frames(),
                    self.cfg.pool_slots,
                    self.cfg.frame_samples,
                    self.alloc_identity(),
                )?;
                if let Some(w) = &self.worker {
                    w.send(RtCmd::ReplaceMic { node_id, new_mic })?;
                }
                self.specs.insert(node_id, new_spec);
                Ok(())
            }
            NodeKindSpec::Speakers(selector) => {
                let ring = self.speaker_rings.get(&node_id).cloned().ok_or_else(|| {
                    Error::Controller(format!("reconfigure_node: unknown speakers {node_id}"))
                })?;
                let (new_tx, new_dev) = open_speakers_ring(
                    node_id,
                    selector,
                    self.cfg.sample_rate,
                    self.cfg.channels,
                    self.block_frames(),
                )?;
                ring.swap(Some(new_tx));
                if let Some(w) = &self.worker {
                    w.send(RtCmd::SetSpeakersDevice(new_dev))?;
                }
                self.collect_garbage();
                self.specs.insert(node_id, new_spec);
                Ok(())
            }
            _ => Err(Error::Controller(
                "reconfigure_node currently supports Mic and Speakers".into(),
            )),
        }
    }

    pub fn node_spec(&self, node_id: NodeId) -> Option<&NodeKindSpec> {
        self.specs.get(&node_id)
    }

    /// Соединяет выход `from` со входом `to` через `RouteTable`.
    pub fn connect(&mut self, from: NodeId, to: NodeId) -> Result<()> {
        let src_topic = self
            .output_topic_of(from)
            .ok_or_else(|| Error::Controller(format!("connect: node {from} has no output")))?;
        let mut draft = self.engine.draft();
        draft.subscribe(to, src_topic);
        self.commit(draft)?;
        self.publish_schema();
        Ok(())
    }

    /// Разрывает связь между выходом `from` и входом `to` через `RouteTable`.
    pub fn disconnect(&mut self, from: NodeId, to: NodeId) -> Result<()> {
        let Some(src_topic) = self.output_topic_of(from) else {
            return Ok(());
        };
        let mut draft = self.engine.draft();
        draft.unsubscribe(to, src_topic);
        self.commit(draft)?;
        self.publish_schema();
        Ok(())
    }

    /// Врезает узел `mid` прямо в существующую связь `from -> to` **одним коммитом**: RT не видит
    /// промежуточного состояния без связи.
    pub fn insert_between(&mut self, from: NodeId, to: NodeId, mid: NodeId) -> Result<()> {
        let src_topic = self.output_topic_of(from).ok_or_else(|| {
            Error::Controller(format!("insert_between: node {from} has no output"))
        })?;
        let mid_topic = self.output_topic_of(mid).ok_or_else(|| {
            Error::Controller(format!("insert_between: node {mid} has no output"))
        })?;

        let mut draft = self.engine.draft();
        draft.unsubscribe(to, src_topic);
        draft.subscribe(mid, src_topic);
        draft.subscribe(to, mid_topic);
        self.commit(draft)?;
        self.publish_schema();
        Ok(())
    }

    /// Удаляет узел с bypass: переподписывает downstream-узлы на upstream-топик.
    pub fn bypass_node(&mut self, id: NodeId) -> Result<()> {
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
        self.commit(draft)?;
        self.roles.remove(&id);
        self.specs.remove(&id);
        self.publish_schema();
        Ok(())
    }

    /// Удаляет узел (Mic, Speakers или процессор) из графа.
    pub fn remove_node(&mut self, id: NodeId) -> Result<()> {
        if let Some(ring) = self.speaker_rings.remove(&id) {
            ring.swap(None);
            let mut draft = self.engine.draft();
            draft.remove_node(id);
            self.commit(draft)?;
            if let Some(w) = &self.worker {
                w.send(RtCmd::RemoveSpeakersDevice(id))?;
            }
            self.roles.remove(&id);
            self.specs.remove(&id);
            self.publish_schema();
            return Ok(());
        }

        if matches!(self.roles.get(&id), Some(NodeRole::Source)) {
            if let Some(w) = &self.worker {
                w.send(RtCmd::RemoveMic(id))?;
            }
        }

        if let Some(net) = &self.net {
            match self.specs.get(&id) {
                Some(NodeKindSpec::NetIn { identity }) => net.unregister_in(*identity),
                Some(NodeKindSpec::NetOut { identity }) => net.unregister_out(*identity),
                _ => {}
            }
        }

        self.bypass_node(id)
    }

    /// Выгружает текущую схему графа в редактируемый декларативный вид [`GraphSchema`].
    pub fn export_schema(&self) -> GraphSchema {
        let nodes = self
            .specs
            .iter()
            .map(|(&id, spec)| GraphNodeSpec {
                id,
                spec: spec.clone(),
            })
            .collect();

        let owner_of: FxHashMap<TopicId, NodeId> = self.engine.with_route(|route| {
            route
                .topic_of
                .iter()
                .map(|(&nid, &tid)| (tid, nid))
                .collect()
        });

        let mut edges = Vec::new();
        self.engine.with_route(|route| {
            for (&dst, in_topics) in &route.subs_of {
                for &tp in in_topics {
                    if let Some(&src) = owner_of.get(&tp) {
                        edges.push(GraphEdgeSpec::new(NodePort::new(src), NodePort::new(dst)));
                    }
                }
            }
        });

        GraphSchema { nodes, edges }
    }

    /// Атомарно приводит живой граф к целевому [`GraphSchema`].
    pub fn apply_schema(&mut self, target: &GraphSchema) -> Result<()> {
        // Фаза 0: чистая проверка цели ДО любых побочных эффектов (открытие устройств, подмены).
        Self::validate_schema(target)?;

        let target_nodes: FxHashMap<NodeId, &NodeKindSpec> =
            target.nodes.iter().map(|n| (n.id, &n.spec)).collect();

        let to_remove: Vec<NodeId> = self
            .specs
            .keys()
            .copied()
            .filter(|id| !target_nodes.contains_key(id))
            .collect();

        let mut draft = self.engine.draft();
        let mut topic_of: FxHashMap<NodeId, TopicId> =
            self.engine.with_route(|route| route.topic_of.clone());

        let mut new_mics = Vec::new();
        let mut new_spks = Vec::new();
        let mut new_rings: Vec<(NodeId, RingOut)> = Vec::new();
        let mut new_roles: Vec<(NodeId, NodeRole)> = Vec::new();
        let mut new_specs: Vec<(NodeId, NodeKindSpec)> = Vec::new();
        let mut reconfigs: Vec<(NodeId, NodeKindSpec)> = Vec::new();

        for node in &target.nodes {
            if let Some(cur_spec) = self.specs.get(&node.id) {
                if cur_spec != &node.spec {
                    match &node.spec {
                        // Смена устройства не трогает граф: выполняется ПОСЛЕ успешного коммита.
                        NodeKindSpec::Mic(_) | NodeKindSpec::Speakers(_) => {
                            reconfigs.push((node.id, node.spec.clone()));
                            continue;
                        }
                        NodeKindSpec::NetIn { .. } | NodeKindSpec::NetOut { .. } => {
                            // При смене identity пересоздаём узел с новыми SPSC-каналами/слотом.
                            continue;
                        }
                        NodeKindSpec::Effect(effect) => {
                            let tp = topic_of
                                .get(&node.id)
                                .copied()
                                .unwrap_or_else(TopicId::new_v4);
                            draft.add_node(
                                node.id,
                                ControllerNode::from_effect_spec(effect.clone()),
                                Some(tp),
                            );
                            topic_of.insert(node.id, tp);
                        }
                        NodeKindSpec::Mixer => {
                            let tp = topic_of
                                .get(&node.id)
                                .copied()
                                .unwrap_or_else(TopicId::new_v4);
                            draft.add_node(
                                node.id,
                                ControllerNode::Mix {
                                    gains: FxHashMap::default(),
                                },
                                Some(tp),
                            );
                            topic_of.insert(node.id, tp);
                        }
                        NodeKindSpec::Passthrough => {
                            let tp = topic_of
                                .get(&node.id)
                                .copied()
                                .unwrap_or_else(TopicId::new_v4);
                            draft.add_node(node.id, ControllerNode::Passthrough, Some(tp));
                            topic_of.insert(node.id, tp);
                        }
                    }
                    new_specs.push((node.id, node.spec.clone()));
                }
                continue;
            }

            match &node.spec {
                NodeKindSpec::Mic(selector) => {
                    let tp = TopicId::new_v4();
                    let identity = self.alloc_identity();
                    let mic = open_mic(
                        node.id,
                        tp,
                        selector,
                        self.cfg.sample_rate,
                        self.cfg.channels,
                        self.block_frames(),
                        self.cfg.pool_slots,
                        self.cfg.frame_samples,
                        identity,
                    )?;
                    draft
                        .add_external_source(node.id, tp, PortSpec::PCM_PLAIN)
                        .set_identity(node.id, identity);
                    topic_of.insert(node.id, tp);
                    new_mics.push(mic);
                    new_roles.push((node.id, NodeRole::Source));
                }
                NodeKindSpec::Speakers(selector) => {
                    let (tx, dev) = open_speakers_ring(
                        node.id,
                        selector,
                        self.cfg.sample_rate,
                        self.cfg.channels,
                        self.block_frames(),
                    )?;
                    let ring = RingOut::new();
                    ring.swap(Some(tx));
                    draft.add_node(node.id, ControllerNode::speakers_sink(ring.clone()), None);
                    new_rings.push((node.id, ring));
                    new_spks.push(dev);
                    new_roles.push((node.id, NodeRole::Sink));
                }
                NodeKindSpec::NetIn { identity } => {
                    let tp = TopicId::new_v4();
                    let (tx, rx) = net_in_channel(64);
                    if let Some(net) = &self.net {
                        net.register_in(*identity, tx);
                    }
                    let net_in = NetInNode::new(
                        *identity,
                        rx,
                        &OpusDecoderConfig::mono_48khz(),
                        RxConfig::default(),
                    )?;
                    draft.add_node(node.id, ControllerNode::NetIn(net_in), Some(tp));
                    topic_of.insert(node.id, tp);
                    new_roles.push((node.id, NodeRole::Source));
                }
                NodeKindSpec::NetOut { identity } => {
                    let (tx, rx) = net_out_channel(64);
                    if let Some(net) = &self.net {
                        net.register_out(*identity, rx);
                    }
                    let net_out = NetOutNode::new(
                        *identity,
                        tx,
                        OpusEncoder::voice_optimized()?,
                        self.cfg.channels,
                    );
                    draft.add_node(node.id, ControllerNode::NetOut(net_out), None);
                    new_roles.push((node.id, NodeRole::Sink));
                }
                NodeKindSpec::Effect(effect) => {
                    let tp = TopicId::new_v4();
                    draft.add_node(
                        node.id,
                        ControllerNode::from_effect_spec(effect.clone()),
                        Some(tp),
                    );
                    topic_of.insert(node.id, tp);
                    new_roles.push((node.id, NodeRole::Effect));
                }
                NodeKindSpec::Mixer => {
                    let tp = TopicId::new_v4();
                    draft.add_node(
                        node.id,
                        ControllerNode::Mix {
                            gains: FxHashMap::default(),
                        },
                        Some(tp),
                    );
                    topic_of.insert(node.id, tp);
                    new_roles.push((node.id, NodeRole::Effect));
                }
                NodeKindSpec::Passthrough => {
                    let tp = TopicId::new_v4();
                    draft.add_node(node.id, ControllerNode::Passthrough, Some(tp));
                    topic_of.insert(node.id, tp);
                    new_roles.push((node.id, NodeRole::Effect));
                }
            }
            new_specs.push((node.id, node.spec.clone()));
        }

        self.engine.with_route(|route| {
            for (&dst, in_topics) in &route.subs_of {
                for &tp in in_topics {
                    draft.unsubscribe(dst, tp);
                }
            }
        });

        for &id in &to_remove {
            if let Some(net) = &self.net {
                match self.specs.get(&id) {
                    Some(NodeKindSpec::NetIn { identity }) => net.unregister_in(*identity),
                    Some(NodeKindSpec::NetOut { identity }) => net.unregister_out(*identity),
                    _ => {}
                }
            }
            draft.remove_node(id);
        }

        for edge in &target.edges {
            let Some(&src_tp) = topic_of.get(&edge.from.node()) else {
                return Err(Error::Controller(format!(
                    "apply_schema: edge source {} has no output",
                    edge.from
                )));
            };
            draft.subscribe(edge.to.node(), src_tp);
        }

        self.commit(draft)?;

        if let Some(w) = &self.worker {
            for &id in &to_remove {
                if self.speaker_rings.contains_key(&id) {
                    w.send(RtCmd::RemoveSpeakersDevice(id))?;
                } else if matches!(self.roles.get(&id), Some(NodeRole::Source)) {
                    w.send(RtCmd::RemoveMic(id))?;
                }
            }
            for mic in new_mics {
                w.send(RtCmd::AddMic(mic))?;
            }
            for dev in new_spks {
                w.send(RtCmd::SetSpeakersDevice(dev))?;
            }
        }

        for id in to_remove {
            // Выход отключается только теперь: при отказе коммита звук не должен пропасть.
            if let Some(ring) = self.speaker_rings.remove(&id) {
                ring.swap(None);
            }
            self.roles.remove(&id);
            self.specs.remove(&id);
        }
        for (id, ring) in new_rings {
            self.speaker_rings.insert(id, ring);
        }
        for (id, role) in new_roles {
            self.roles.insert(id, role);
        }
        for (id, spec) in new_specs {
            self.specs.insert(id, spec);
        }

        self.publish_schema();

        // Смена устройств существующих узлов — после коммита графа (граф уже согласован).
        for (id, spec) in reconfigs {
            self.reconfigure_node(id, spec)?;
        }
        Ok(())
    }

    /// Проверяет `GraphSchema` без побочных эффектов: уникальность id, существование концов рёбер,
    /// наличие выхода у источника ребра и входа у приёмника.
    fn validate_schema(target: &GraphSchema) -> Result<()> {
        let mut kinds: FxHashMap<NodeId, &NodeKindSpec> = FxHashMap::default();
        for n in &target.nodes {
            if kinds.insert(n.id, &n.spec).is_some() {
                return Err(Error::Controller(format!(
                    "apply_schema: duplicate node id {}",
                    n.id
                )));
            }
        }
        for e in &target.edges {
            let from = kinds.get(&e.from.node()).ok_or_else(|| {
                Error::Controller(format!(
                    "apply_schema: edge source {} not in schema",
                    e.from
                ))
            })?;
            let to = kinds.get(&e.to.node()).ok_or_else(|| {
                Error::Controller(format!("apply_schema: edge target {} not in schema", e.to))
            })?;
            if e.from.node() == e.to.node() {
                return Err(Error::Controller(format!(
                    "apply_schema: self loop on {}",
                    e.from
                )));
            }
            if matches!(from, NodeKindSpec::Speakers(_)) {
                return Err(Error::Controller(format!(
                    "apply_schema: speakers {} has no output",
                    e.from
                )));
            }
            if matches!(to, NodeKindSpec::Mic(_)) {
                return Err(Error::Controller(format!(
                    "apply_schema: mic {} has no input",
                    e.to
                )));
            }
            if matches!(
                from,
                NodeKindSpec::Speakers(_) | NodeKindSpec::NetOut { .. }
            ) {
                return Err(Error::Controller(format!(
                    "apply_schema: node {} has no output",
                    e.from
                )));
            }
            if matches!(to, NodeKindSpec::Mic(_) | NodeKindSpec::NetIn { .. }) {
                return Err(Error::Controller(format!(
                    "apply_schema: node {} has no input",
                    e.to
                )));
            }
        }
        Ok(())
    }

    pub fn output_topic_of(&self, node_id: NodeId) -> Option<TopicId> {
        self.engine
            .with_route(|route| route.topic_of.get(&node_id).copied())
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

    /// Подключает тестовую ветку из пресета. Топики пресета должны существовать в живом графе;
    /// тестовые узлы видны в схеме с ролью [`NodeRole::Test`].
    pub fn attach_test(&mut self, preset_name: &str) -> Result<TestSession> {
        let preset = load_preset(preset_name)?;
        preset.expectations.check()?;
        let session = TestSession::attach(&mut self.engine, preset)?;
        self.commits += 1;
        for &id in session.attached_nodes() {
            self.roles.insert(id, NodeRole::Test);
        }
        self.collect_garbage();
        self.publish_schema();
        Ok(session)
    }

    /// Снимает тестовую ветку, подключённую `attach_test`.
    pub fn detach_test(&mut self, session: TestSession) -> Result<()> {
        let ids = session.attached_nodes().to_vec();
        let mut draft = self.engine.draft();
        for &id in &ids {
            draft.remove_node(id);
        }
        self.commit(draft)?;
        for id in ids {
            self.roles.remove(&id);
        }
        self.publish_schema();
        Ok(())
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
                    role: self.roles.get(&id).copied().unwrap_or(NodeRole::Effect),
                    input_topics: in_topics.clone(),
                    output_topic,
                    cost_last_ns: cost.map_or(0, |c| c.last_ns),
                    cost_avg_ns: cost.map_or(0, |c| c.avg_ns()),
                    cost_max_ns: cost.map_or(0, |c| c.max_ns),
                    is_test: matches!(self.roles.get(&id), Some(NodeRole::Test)),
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

impl Drop for MediaController {
    fn drop(&mut self) {
        self.stop();
    }
}
