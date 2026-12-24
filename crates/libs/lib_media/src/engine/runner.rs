//! RT-раннер графа для `AudioEngine<N>`.
//!
//! Исполняет узлы строго в предрасчитанном порядке `RouteTable::exec_order`,
//! собирая входы из буфера кадра текущего тика и раскладывая выходы по топикам.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use lib_utils::time::Instant;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use vibraudio::core::Channels;

use crate::engine::ParamReceiver;

use super::bus::{NodeId, TopicId};
use super::frame::{FramePool, PcmFrame};
use super::kind::AudioPcmKind;
use super::node::{AudioProcessCtx, Node};
use super::route::RouteTable;

/// Снимок стоимости исполнения одного узла (читается с control-потока без блокировок).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeCostSnapshot {
    /// Идентификатор узла.
    pub node_id: NodeId,
    /// Количество вызовов `process`.
    pub calls: u64,
    /// Длительность последнего вызова (нс).
    pub last_ns: u64,
    /// Суммарная длительность всех вызовов (нс).
    pub total_ns: u64,
    /// Максимальная зафиксированная длительность (нс).
    pub max_ns: u64,
}

impl NodeCostSnapshot {
    /// Средняя стоимость одного вызова (нс).
    #[inline]
    pub fn avg_ns(&self) -> u64 {
        self.total_ns.checked_div(self.calls).unwrap_or(0)
    }
}

/// Снимок агрегированных метрик `AudioRunner`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TickStatsSnapshot {
    /// Количество выполненных тиков.
    pub ticks: u64,
    /// Длительность последнего тика (нс).
    pub last_tick_ns: u64,
    /// Суммарная длительность всех тиков (нс).
    pub total_tick_ns: u64,
    /// Максимальная длительность тика (нс).
    pub max_tick_ns: u64,
    /// Сколько раз пул кадров исчерпался при обработке узла.
    pub pool_exhausted: u64,
    /// Сколько обновлений параметров применено через `ParamReceiver`.
    pub param_updates: u64,
    /// Статистика стоимости по каждому наблюдавшемуся узлу.
    pub per_node: Vec<NodeCostSnapshot>,
}

impl TickStatsSnapshot {
    /// Средняя длительность одного тика (нс).
    #[inline]
    pub fn avg_tick_ns(&self) -> u64 {
        self.total_tick_ns.checked_div(self.ticks).unwrap_or(0)
    }
}

struct NodeCostSlot {
    id_hi: AtomicU64,
    id_lo: AtomicU64,
    calls: AtomicU64,
    last_ns: AtomicU64,
    total_ns: AtomicU64,
    max_ns: AtomicU64,
}

impl NodeCostSlot {
    fn empty() -> Self {
        Self {
            id_hi: AtomicU64::new(0),
            id_lo: AtomicU64::new(0),
            calls: AtomicU64::new(0),
            last_ns: AtomicU64::new(0),
            total_ns: AtomicU64::new(0),
            max_ns: AtomicU64::new(0),
        }
    }

    #[inline]
    fn record(&self, elapsed_ns: u64) {
        self.calls.fetch_add(1, Ordering::Relaxed);
        self.last_ns.store(elapsed_ns, Ordering::Relaxed);
        self.total_ns.fetch_add(elapsed_ns, Ordering::Relaxed);
        self.max_ns.fetch_max(elapsed_ns, Ordering::Relaxed);
    }

    #[inline]
    fn set_id(&self, id: NodeId) {
        let raw = id.0.as_u128();
        self.id_hi.store((raw >> 64) as u64, Ordering::Relaxed);
        self.id_lo.store(raw as u64, Ordering::Release);
    }

    #[inline]
    fn read_id(&self) -> Option<NodeId> {
        let lo = self.id_lo.load(Ordering::Acquire);
        let hi = self.id_hi.load(Ordering::Relaxed);
        let raw = ((hi as u128) << 64) | (lo as u128);
        if raw == 0 {
            None
        } else {
            Some(NodeId::from_u128(raw))
        }
    }
}

/// Lock-free, zero-alloc таблица метрик тиков и стоимости узлов.
///
/// Создаётся на control-потоке с фиксированной вместимостью `max_nodes`, передаётся
/// в [`AudioRunner::with_metrics`] и безопасно читается с control/UI-потока через [`Self::snapshot`].
pub struct RunnerMetrics {
    ticks: AtomicU64,
    last_tick_ns: AtomicU64,
    total_tick_ns: AtomicU64,
    max_tick_ns: AtomicU64,
    pool_exhausted: AtomicU64,
    param_updates: AtomicU64,
    next_slot: AtomicU64,
    slots: Box<[NodeCostSlot]>,
}

impl RunnerMetrics {
    /// Выделяет фиксированную таблицу на `max_nodes` узлов (аллокация только при создании).
    pub fn new(max_nodes: usize) -> Self {
        let cap = max_nodes.max(1);
        let mut slots = Vec::with_capacity(cap);
        for _ in 0..cap {
            slots.push(NodeCostSlot::empty());
        }
        Self {
            ticks: AtomicU64::new(0),
            last_tick_ns: AtomicU64::new(0),
            total_tick_ns: AtomicU64::new(0),
            max_tick_ns: AtomicU64::new(0),
            pool_exhausted: AtomicU64::new(0),
            param_updates: AtomicU64::new(0),
            next_slot: AtomicU64::new(0),
            slots: slots.into_boxed_slice(),
        }
    }

    #[inline]
    pub(crate) fn capacity(&self) -> usize {
        self.slots.len()
    }

    #[inline]
    fn claim_slot(&self, id: NodeId) -> Option<usize> {
        let idx = self.next_slot.fetch_add(1, Ordering::Relaxed) as usize;
        if idx >= self.slots.len() {
            return None;
        }
        self.slots[idx].set_id(id);
        Some(idx)
    }

    #[inline]
    fn record_node(&self, slot_idx: usize, elapsed_ns: u64) {
        if let Some(slot) = self.slots.get(slot_idx) {
            slot.record(elapsed_ns);
        }
    }

    #[inline]
    fn record_tick(&self, elapsed_ns: u64) {
        self.ticks.fetch_add(1, Ordering::Relaxed);
        self.last_tick_ns.store(elapsed_ns, Ordering::Relaxed);
        self.total_tick_ns.fetch_add(elapsed_ns, Ordering::Relaxed);
        self.max_tick_ns.fetch_max(elapsed_ns, Ordering::Relaxed);
    }

    #[inline]
    fn record_pool_exhausted(&self) {
        self.pool_exhausted.fetch_add(1, Ordering::Relaxed);
    }

    #[inline]
    fn record_param_updates(&self, count: usize) {
        if count > 0 {
            self.param_updates
                .fetch_add(count as u64, Ordering::Relaxed);
        }
    }

    /// Читает согласованный снимок метрик (вызывать с control/UI-потока).
    pub fn snapshot(&self) -> TickStatsSnapshot {
        let mut per_node = Vec::with_capacity(self.slots.len());
        for slot in &self.slots {
            let Some(node_id) = slot.read_id() else {
                continue;
            };
            per_node.push(NodeCostSnapshot {
                node_id,
                calls: slot.calls.load(Ordering::Relaxed),
                last_ns: slot.last_ns.load(Ordering::Relaxed),
                total_ns: slot.total_ns.load(Ordering::Relaxed),
                max_ns: slot.max_ns.load(Ordering::Relaxed),
            });
        }
        TickStatsSnapshot {
            ticks: self.ticks.load(Ordering::Relaxed),
            last_tick_ns: self.last_tick_ns.load(Ordering::Relaxed),
            total_tick_ns: self.total_tick_ns.load(Ordering::Relaxed),
            max_tick_ns: self.max_tick_ns.load(Ordering::Relaxed),
            pool_exhausted: self.pool_exhausted.load(Ordering::Relaxed),
            param_updates: self.param_updates.load(Ordering::Relaxed),
            per_node,
        }
    }

    /// Сбрасывает счётчики длительностей и вызовов (идентификаторы слотов сохраняются).
    pub fn reset_counters(&self) {
        self.ticks.store(0, Ordering::Relaxed);
        self.last_tick_ns.store(0, Ordering::Relaxed);
        self.total_tick_ns.store(0, Ordering::Relaxed);
        self.max_tick_ns.store(0, Ordering::Relaxed);
        self.pool_exhausted.store(0, Ordering::Relaxed);
        self.param_updates.store(0, Ordering::Relaxed);
        for slot in &self.slots {
            slot.calls.store(0, Ordering::Relaxed);
            slot.last_ns.store(0, Ordering::Relaxed);
            slot.total_ns.store(0, Ordering::Relaxed);
            slot.max_ns.store(0, Ordering::Relaxed);
        }
    }
}

/// Состояние одного RT-раннера для `AudioPcmKind`.
pub struct AudioRunner {
    pool: FramePool,
    sample_rate: u32,
    channels: Channels,
    frame_samples: usize,
    seq: u32,
    timestamp: u64,
    /// Плоская арена кадров текущего тика (индексируется через `ExecPlan`).
    topic_slots: Vec<Option<PcmFrame>>,
    /// Снимок `topic_to_slot` последнего тика для `frame(topic)`.
    last_topic_slots: FxHashMap<TopicId, usize>,
    /// Переиспользуемый список входов для одного узла (очищается без деаллокации).
    inputs_buf: Vec<PcmFrame>,
    /// Неблокирующий SPSC-приёмник команд параметров.
    param_rx: Option<ParamReceiver>,
    /// Опциональный lock-free сборщик метрик тиков и per-node стоимости.
    metrics: Option<Arc<RunnerMetrics>>,
    /// Предвыделенная карта `NodeId -> slot index` в `metrics`.
    metric_slots: FxHashMap<NodeId, usize>,
}

impl AudioRunner {
    pub fn new(
        pool: FramePool,
        sample_rate: u32,
        channels: Channels,
        frame_samples: usize,
        max_topics: usize,
        max_inputs_per_node: usize,
    ) -> Self {
        Self {
            pool,
            sample_rate,
            channels,
            frame_samples,
            seq: 0,
            timestamp: 0,
            topic_slots: Vec::with_capacity(max_topics),
            last_topic_slots: FxHashMap::with_capacity_and_hasher(max_topics, Default::default()),
            inputs_buf: Vec::with_capacity(max_inputs_per_node),
            param_rx: None,
            metrics: None,
            metric_slots: FxHashMap::default(),
        }
    }

    /// Подключает SPSC-очередь команд параметров к раннеру.
    pub fn with_param_receiver(mut self, param_rx: ParamReceiver) -> Self {
        self.param_rx = Some(param_rx);
        self
    }

    /// Подключает lock-free сборщик метрик тиков и стоимости узлов.
    /// Предвыделяет локальный индекс под `metrics.slots.len()`, чтобы на RT не было аллокаций.
    pub fn with_metrics(mut self, metrics: Arc<RunnerMetrics>) -> Self {
        let cap = metrics.capacity();
        self.metric_slots = FxHashMap::with_capacity_and_hasher(cap, Default::default());
        self.metrics = Some(metrics);
        self
    }

    #[inline]
    fn metric_slot_for(&mut self, node_id: NodeId) -> Option<usize> {
        let metrics = self.metrics.as_ref()?;
        if let Some(&idx) = self.metric_slots.get(&node_id) {
            return Some(idx);
        }
        if self.metric_slots.len() >= metrics.capacity() {
            return None;
        }
        let idx = metrics.claim_slot(node_id)?;
        self.metric_slots.insert(node_id, idx);
        Some(idx)
    }

    /// Один RT-тик по текущему снимку `route`.
    ///
    /// `external_inputs` — кадры от источников вне графа (например, `CaptureSource` или сеть).
    /// Для каждого узла из `route.exec_order` собираются готовые входные кадры,
    /// выделяется слот в `FramePool` и вызывается `Node::process`.
    pub fn tick<N: Node<AudioPcmKind>>(
        &mut self,
        route: &RouteTable,
        nodes: &mut FxHashMap<NodeId, N>,
        external_inputs: &[(TopicId, PcmFrame)],
    ) {
        let tick_start = self.metrics.as_ref().map(|_| Instant::now());

        if let Some(rx) = self.param_rx.as_mut() {
            let applied = rx.drain_into(nodes);
            if let Some(metrics) = self.metrics.as_ref() {
                metrics.record_param_updates(applied);
            }
        }

        let plan = &route.exec_plan;
        if self.topic_slots.len() < plan.num_slots {
            self.topic_slots.resize_with(plan.num_slots, || None);
        }
        for slot in &mut self.topic_slots[..plan.num_slots] {
            *slot = None;
        }

        // Раскладываем внешние кадры по слотам арены.
        for &(topic, ref frame) in external_inputs {
            if let Some(&slot) = plan.topic_to_slot.get(&topic) {
                self.topic_slots[slot] = Some(frame.clone());
            }
        }

        let seq = self.seq;
        let timestamp = self.timestamp;

        for step in &plan.steps {
            if !nodes.contains_key(&step.node_id) {
                continue;
            }

            let slot_idx = if self.metrics.is_some() {
                self.metric_slot_for(step.node_id)
            } else {
                None
            };

            let Some(node) = nodes.get_mut(&step.node_id) else {
                continue;
            };

            self.inputs_buf.clear();
            for &in_slot in &step.inputs {
                if let Some(frame) = &self.topic_slots[in_slot] {
                    self.inputs_buf.push(frame.clone());
                }
            }

            // Позиция в медиапотоке наследуется от основного входа: обработка не меняет время
            // кадра (иначе пропуски захвата/DTX терялись бы). У источников без входов — счётчик тиков.
            let media_ts = self.inputs_buf.first().map_or(timestamp, |f| f.timestamp);

            let ctx = AudioProcessCtx {
                sample_rate: self.sample_rate,
                channels: self.channels,
                timestamp: media_ts,
                seq,
                out_identity: step.out_identity,
            };

            let node_start = slot_idx.map(|_| Instant::now());

            if let Some(out_slot) = step.output {
                let inputs = &self.inputs_buf;
                let Some(mut frame) = self.pool.produce_frame(
                    self.frame_samples,
                    self.sample_rate,
                    self.channels,
                    ctx.out_identity,
                    |out| node.process(&ctx, inputs, out),
                ) else {
                    if let Some(metrics) = self.metrics.as_ref() {
                        metrics.record_pool_exhausted();
                    }
                    continue;
                };
                frame.timestamp = media_ts;
                frame.seq = seq;
                self.topic_slots[out_slot] = Some(frame);
            } else {
                node.process(&ctx, &self.inputs_buf, &mut []);
            }

            if let (Some(metrics), Some(idx)) = (self.metrics.as_ref(), slot_idx) {
                let elapsed =
                    node_start.map_or(0, |s| s.elapsed().as_nanos().min(u64::MAX as u128) as u64);
                metrics.record_node(idx, elapsed);
            }
        }

        self.inputs_buf.clear();

        if let Some(metrics) = self.metrics.as_ref() {
            let elapsed =
                tick_start.map_or(0, |s| s.elapsed().as_nanos().min(u64::MAX as u128) as u64);
            metrics.record_tick(elapsed);
        }

        self.seq = self.seq.wrapping_add(1);
        self.timestamp = self
            .timestamp
            .wrapping_add((self.frame_samples / self.channels.as_usize().max(1)) as u64);
    }

    /// Позиция тик-счётчика (отсчётов на канал): таймстамп для источников без входов.
    pub fn tick_position(&self) -> u64 {
        self.timestamp
    }

    /// Возвращает кадр, опубликованный в `topic` на последнем тике.
    #[inline]
    pub fn frame(&self, route: &RouteTable, topic: TopicId) -> Option<&PcmFrame> {
        let slot = route.exec_plan.slot_of(topic)?;
        self.topic_slots.get(slot)?.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use lib_protocol::{Identity, Slot, Ssrc};
    use lib_utils::alloc::tracker::measure_allocs;
    use lib_utils::test::target_test;

    use super::*;
    use crate::engine::bus::Subscription;
    use crate::engine::node::{NodeSpec, ParamId};
    use crate::engine::route::PortSpec;

    enum TestNode {
        Gain { factor: f32 },
        Sink { last_sample: f32 },
    }

    impl Node<AudioPcmKind> for TestNode {
        fn spec(&self) -> NodeSpec {
            match self {
                TestNode::Gain { .. } => NodeSpec {
                    name: "gain",
                    inputs: &[PortSpec::PCM_PLAIN],
                    output: Some(PortSpec::PCM_PLAIN),
                    latency_frames: 0,
                },
                TestNode::Sink { .. } => NodeSpec {
                    name: "sink",
                    inputs: &[PortSpec::PCM_PLAIN],
                    output: None,
                    latency_frames: 0,
                },
            }
        }

        fn process(&mut self, _ctx: &AudioProcessCtx, inputs: &[PcmFrame], out: &mut [f32]) {
            match self {
                TestNode::Gain { factor } => {
                    if let Some(inp) = inputs.first() {
                        for (dst, &src) in out.iter_mut().zip(inp.samples.iter()) {
                            *dst = src * *factor;
                        }
                    } else {
                        out.fill(0.0);
                    }
                }
                TestNode::Sink { last_sample } => {
                    if let Some(inp) = inputs.first() {
                        *last_sample = inp.samples.first().copied().unwrap_or(0.0);
                    }
                }
            }
        }

        fn set_param(&mut self, _id: ParamId, value: f32) {
            if let TestNode::Gain { factor } = self {
                *factor = value;
            }
        }
    }

    #[target_test]
    fn tick_processes_chain_with_zero_allocs() {
        const SR: u32 = 48_000;
        const FRAME_LEN: usize = 960;

        let ext_id = NodeId::from_u128(1);
        let gain_id = NodeId::from_u128(2);
        let sink_id = NodeId::from_u128(3);
        let t_ext = TopicId::from_u128(10);
        let t_gain = TopicId::from_u128(20);

        let mut rt = RouteTable::new();
        rt.register_node_with_ports(ext_id, Some(t_ext), Some(PortSpec::PCM_PLAIN), &[]);
        rt.register_node_with_ports(
            gain_id,
            Some(t_gain),
            Some(PortSpec::PCM_PLAIN),
            &[PortSpec::PCM_PLAIN],
        );
        rt.register_node_with_ports(sink_id, None, None, &[PortSpec::PCM_PLAIN]);
        rt.add_subscription(Subscription::audio(gain_id, t_ext));
        rt.add_subscription(Subscription::audio(sink_id, t_gain));
        rt.validate().expect("route must be valid");

        let mut nodes = FxHashMap::default();
        nodes.insert(gain_id, TestNode::Gain { factor: 2.0 });
        nodes.insert(sink_id, TestNode::Sink { last_sample: 0.0 });

        let mut input_pool = FramePool::new(2, FRAME_LEN);
        let runner_pool = FramePool::new(4, FRAME_LEN);
        let mut runner = AudioRunner::new(runner_pool, SR, Channels::Mono, FRAME_LEN, 8, 4);

        let input_frame = input_pool
            .produce_frame(FRAME_LEN, SR, Channels::Mono, Identity::default(), |buf| {
                buf.fill(0.25)
            })
            .expect("input slot");
        let ext_inputs = [(t_ext, input_frame)];

        // Прогрев одного тика (на случай ленивой инициализации внутренних структур).
        runner.tick(&rt, &mut nodes, &ext_inputs);

        let (count, bytes) = measure_allocs(|| {
            for _ in 0..1_000 {
                runner.tick(&rt, &mut nodes, &ext_inputs);
            }
        });

        assert_eq!(
            (count, bytes),
            (0, 0),
            "AudioRunner::tick must not allocate"
        );
        match nodes.get(&sink_id) {
            Some(TestNode::Sink { last_sample }) => assert_eq!(*last_sample, 0.5),
            _ => panic!("sink node missing"),
        }
    }

    #[target_test]
    fn output_frames_carry_the_node_identity_from_the_route() {
        let src = NodeId::from_u128(1);
        let gain = NodeId::from_u128(2);
        let t_src = TopicId::from_u128(10);
        let t_gain = TopicId::from_u128(20);
        let gain_identity = Identity(Ssrc(77), Slot(3));

        let mut rt = RouteTable::new();
        rt.register_node_with_ports(src, Some(t_src), Some(PortSpec::PCM_PLAIN), &[]);
        rt.register_node_with_ports(
            gain,
            Some(t_gain),
            Some(PortSpec::PCM_PLAIN),
            &[PortSpec::PCM_PLAIN],
        );
        rt.add_subscription(Subscription::audio(gain, t_src));
        rt.set_identity(gain, gain_identity);
        rt.validate().unwrap();

        let mut nodes = FxHashMap::default();
        nodes.insert(gain, TestNode::Gain { factor: 1.0 });

        let mut input_pool = FramePool::new(2, 64);
        let mut runner = AudioRunner::new(FramePool::new(4, 64), 48_000, Channels::Mono, 64, 4, 4);
        let frame = input_pool
            .produce_frame(64, 48_000, Channels::Mono, Identity::default(), |b| {
                b.fill(0.5)
            })
            .unwrap();
        runner.tick(&rt, &mut nodes, &[(t_src, frame)]);

        assert_eq!(runner.frame(&rt, t_gain).unwrap().identity, gain_identity);
    }

    #[target_test]
    fn tick_does_not_pin_input_frames_after_the_last_node_ran() {
        // Регресс: `inputs_buf` держал клоны входов последнего узла между тиками, и пул
        // внешних кадров на 2 слота исчерпывался, как только узлов в графе не оставалось.
        let src = NodeId::from_u128(1);
        let gain = NodeId::from_u128(2);
        let t_src = TopicId::from_u128(10);
        let t_gain = TopicId::from_u128(20);

        let mut with_node = RouteTable::new();
        with_node.register_node_with_ports(src, Some(t_src), Some(PortSpec::PCM_PLAIN), &[]);
        with_node.register_node_with_ports(
            gain,
            Some(t_gain),
            Some(PortSpec::PCM_PLAIN),
            &[PortSpec::PCM_PLAIN],
        );
        with_node.add_subscription(Subscription::audio(gain, t_src));
        with_node.validate().unwrap();

        let mut only_source = RouteTable::new();
        only_source.register_node_with_ports(src, Some(t_src), Some(PortSpec::PCM_PLAIN), &[]);

        let mut nodes = FxHashMap::default();
        nodes.insert(gain, TestNode::Gain { factor: 1.0 });

        let mut input_pool = FramePool::new(2, 64);
        let mut runner = AudioRunner::new(FramePool::new(4, 64), 48_000, Channels::Mono, 64, 4, 4);

        let f = input_pool
            .produce_frame(64, 48_000, Channels::Mono, Identity::default(), |b| {
                b.fill(0.5)
            })
            .unwrap();
        runner.tick(&with_node, &mut nodes, &[(t_src, f)]);

        let mut no_nodes: FxHashMap<NodeId, TestNode> = FxHashMap::default();
        for _ in 0..10 {
            let f = input_pool
                .produce_frame(64, 48_000, Channels::Mono, Identity::default(), |b| {
                    b.fill(0.5)
                })
                .expect("пул внешних кадров исчерпан: раннер удерживает клоны между тиками");
            runner.tick(&only_source, &mut no_nodes, &[(t_src, f)]);
        }
    }

    /// Референсный обход через `FxHashMap` (старый on-fly интерпретатор) для сверки с `ExecPlan`.
    fn run_interpreted_ref<N: Node<AudioPcmKind>>(
        route: &RouteTable,
        nodes: &mut FxHashMap<NodeId, N>,
        pool: &mut FramePool,
        sr: u32,
        ch: Channels,
        frame_samples: usize,
        external_inputs: &[(TopicId, PcmFrame)],
    ) -> FxHashMap<TopicId, PcmFrame> {
        let mut topic_frames: FxHashMap<TopicId, PcmFrame> = FxHashMap::default();
        for (topic, frame) in external_inputs {
            topic_frames.insert(*topic, frame.clone());
        }
        let mut inputs_buf = Vec::new();
        for &node_id in &route.exec_order {
            let Some(node) = nodes.get_mut(&node_id) else {
                continue;
            };
            inputs_buf.clear();
            if let Some(in_topics) = route.subs_of.get(&node_id) {
                for topic in in_topics {
                    if let Some(frame) = topic_frames.get(topic) {
                        inputs_buf.push(frame.clone());
                    }
                }
            }
            let ctx = AudioProcessCtx {
                sample_rate: sr,
                channels: ch,
                timestamp: 0,
                seq: 0,
                out_identity: route.identity_of.get(&node_id).copied().unwrap_or_default(),
            };
            if let Some(&out_topic) = route.topic_of.get(&node_id) {
                let frame = pool
                    .produce_frame(frame_samples, sr, ch, ctx.out_identity, |out| {
                        node.process(&ctx, &inputs_buf, out)
                    })
                    .unwrap();
                topic_frames.insert(out_topic, frame);
            } else {
                node.process(&ctx, &inputs_buf, &mut []);
            }
        }
        topic_frames
    }

    #[target_test]
    fn exec_plan_matches_interpreted_bit_exact() {
        const SR: u32 = 48_000;
        const FRAME_LEN: usize = 64;

        let ext_a = NodeId::from_u128(1);
        let ext_b = NodeId::from_u128(2);
        let gain_a = NodeId::from_u128(3);
        let gain_b = NodeId::from_u128(4);
        let sink = NodeId::from_u128(5);

        let t_ext_a = TopicId::from_u128(10);
        let t_ext_b = TopicId::from_u128(11);
        let t_gain_a = TopicId::from_u128(20);
        let t_gain_b = TopicId::from_u128(21);

        let mut rt = RouteTable::new();
        rt.register_node_with_ports(ext_a, Some(t_ext_a), Some(PortSpec::PCM_PLAIN), &[]);
        rt.register_node_with_ports(ext_b, Some(t_ext_b), Some(PortSpec::PCM_PLAIN), &[]);
        rt.register_node_with_ports(
            gain_a,
            Some(t_gain_a),
            Some(PortSpec::PCM_PLAIN),
            &[PortSpec::PCM_PLAIN],
        );
        rt.register_node_with_ports(
            gain_b,
            Some(t_gain_b),
            Some(PortSpec::PCM_PLAIN),
            &[PortSpec::PCM_PLAIN],
        );
        rt.register_node_with_ports(sink, None, None, &[PortSpec::PCM_PLAIN]);

        rt.add_subscription(Subscription::audio(gain_a, t_ext_a));
        rt.add_subscription(Subscription::audio(gain_b, t_ext_b));
        rt.add_subscription(Subscription::audio(sink, t_gain_a));
        rt.add_subscription(Subscription::audio(sink, t_gain_b));
        rt.validate().unwrap();

        let mut nodes_compiled = FxHashMap::default();
        nodes_compiled.insert(gain_a, TestNode::Gain { factor: 0.75 });
        nodes_compiled.insert(gain_b, TestNode::Gain { factor: 1.5 });
        nodes_compiled.insert(sink, TestNode::Sink { last_sample: 0.0 });

        let mut nodes_ref = FxHashMap::default();
        nodes_ref.insert(gain_a, TestNode::Gain { factor: 0.75 });
        nodes_ref.insert(gain_b, TestNode::Gain { factor: 1.5 });
        nodes_ref.insert(sink, TestNode::Sink { last_sample: 0.0 });

        let mut in_pool = FramePool::new(4, FRAME_LEN);
        let fa = in_pool
            .produce_frame(FRAME_LEN, SR, Channels::Mono, Identity::default(), |b| {
                for (i, x) in b.iter_mut().enumerate() {
                    *x = (i as f32) * 0.01 - 0.3;
                }
            })
            .unwrap();
        let fb = in_pool
            .produce_frame(FRAME_LEN, SR, Channels::Mono, Identity::default(), |b| {
                for (i, x) in b.iter_mut().enumerate() {
                    *x = ((i * 3) as f32) * 0.005;
                }
            })
            .unwrap();
        let ext_inputs = [(t_ext_a, fa), (t_ext_b, fb)];

        let mut runner = AudioRunner::new(
            FramePool::new(8, FRAME_LEN),
            SR,
            Channels::Mono,
            FRAME_LEN,
            8,
            4,
        );
        runner.tick(&rt, &mut nodes_compiled, &ext_inputs);

        let mut ref_pool = FramePool::new(8, FRAME_LEN);
        let ref_frames = run_interpreted_ref(
            &rt,
            &mut nodes_ref,
            &mut ref_pool,
            SR,
            Channels::Mono,
            FRAME_LEN,
            &ext_inputs,
        );

        for tp in [t_gain_a, t_gain_b] {
            let compiled = runner.frame(&rt, tp).expect("compiled frame");
            let expected = ref_frames.get(&tp).expect("ref frame");
            assert_eq!(compiled.samples.len(), expected.samples.len());
            for (c, e) in compiled.samples.iter().zip(expected.samples.iter()) {
                assert_eq!(c.to_bits(), e.to_bits(), "bit mismatch on topic {tp}");
            }
        }
    }

    #[target_test]
    fn node_outputs_inherit_the_media_position_of_their_input() {
        let src = NodeId::from_u128(1);
        let gain = NodeId::from_u128(2);
        let t_src = TopicId::from_u128(10);
        let t_gain = TopicId::from_u128(20);

        let mut rt = RouteTable::new();
        rt.register_node_with_ports(src, Some(t_src), Some(PortSpec::PCM_PLAIN), &[]);
        rt.register_node_with_ports(
            gain,
            Some(t_gain),
            Some(PortSpec::PCM_PLAIN),
            &[PortSpec::PCM_PLAIN],
        );
        rt.add_subscription(Subscription::audio(gain, t_src));
        rt.validate().unwrap();

        let mut nodes = FxHashMap::default();
        nodes.insert(gain, TestNode::Gain { factor: 1.0 });

        let mut input_pool = FramePool::new(2, 64);
        let mut runner = AudioRunner::new(FramePool::new(4, 64), 48_000, Channels::Mono, 64, 4, 4);

        // Источник отдаёт кадр с позицией 123_456, тик раннера при этом другой: выход обработки
        // обязан сохранить позицию источника, а не подставлять номер тика.
        let mut f = input_pool
            .produce_frame(64, 48_000, Channels::Mono, Identity::default(), |b| {
                b.fill(0.5)
            })
            .unwrap();
        f.timestamp = 123_456;
        runner.tick(&rt, &mut nodes, &[(t_src, f)]);
        assert_eq!(runner.frame(&rt, t_gain).unwrap().timestamp, 123_456);
    }

    #[target_test]
    fn tick_position_advances_in_frames_per_channel() {
        let mut stereo =
            AudioRunner::new(FramePool::new(4, 128), 48_000, Channels::Stereo, 128, 4, 4);
        let rt = RouteTable::new();
        let mut nodes: FxHashMap<NodeId, TestNode> = FxHashMap::default();
        stereo.tick(&rt, &mut nodes, &[]);
        stereo.tick(&rt, &mut nodes, &[]);
        assert_eq!(stereo.tick_position(), 128); // 2 тика × 64 кадра (128 интерлив-сэмплов / 2)
    }
}
