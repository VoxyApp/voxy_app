//! Real-time медиа-движок `lib_media::engine` со статической диспатчеризацией.
//!
//! Особенности архитектуры:
//! - Параметризация по [`EngineKind`] (как `BusKind` в `lib_bus`): один граф на один домен данных,
//!   без `match` по типу данных и без `vtable`.
//! - Атомарное обновление маршрутов через `lib_protocol::state::StateWriter`/`StateReader`.
//! - Транзакционные правки схемы через [`Engine::draft`] и [`Engine::apply_draft`]
//!   с полной проверкой типов портов (`PortSpec`), флага шифрования и ацикличности.

pub mod bus;
pub mod capture;
pub mod describe;
pub mod frame;
pub mod graph;
pub mod io_loopback;
pub mod kind;
pub mod node;
pub mod nodes;
pub mod params;
pub mod playback;
pub mod port;
pub mod route;
pub mod rt;
pub mod runner;
pub mod schema_errors;
pub mod sim_clock;
pub mod spsc;
pub mod stream_rx;

use std::marker::PhantomData;
use std::sync::Arc;

use lib_protocol::Identity;
use lib_utils::state::{StateHandle, StateReader, StateWriter};
use rustc_hash::FxHashMap;
use vibraudio::core::Channels;

use rt::{Garbage, RtLink, RtMsg};

pub use bus::{
    AUDIO_CHANNEL_CAPACITY, AUDIO_OVERFLOW_POLICY, CMD_CHANNEL_CAPACITY, CMD_OVERFLOW_POLICY,
    NodeId, Subscription, SubscriptionTarget, TopicId,
};
pub use capture::CaptureSource;
pub use frame::{FramePool, PcmFrame, PooledSamples};
pub use graph::{CommitReport, DraftGraph};
pub use io_loopback::AudioIoPipeline;
pub use kind::{AudioPcmKind, EngineKind};
pub use node::{
    AudioPrepareCtx, AudioProcessCtx, LoopNode, LoopStep, LoopStop, Node, NodeSpec, ParamId,
    PrepareCtx, ProcessCtx, RunAllIters,
};
pub use params::{ParamCmd, ParamReceiver, ParamSender, param_channel};
pub use playback::PlaybackSink;
pub use port::{NodePort, PortIndex};
pub use route::{PortFlags, PortSpec, RouteTable};
pub use rt::EngineRt;
pub use runner::{AudioRunner, NodeCostSnapshot, RunnerMetrics, TickStatsSnapshot};
pub use schema_errors::{SchemaError, SchemaErrors, format_schema_errors};
pub use sim_clock::SimClock;
pub use stream_rx::{PushOutcome, RxConfig, RxEvent, RxStats, StreamRx};

/// Специализированный движок для несжатого аудио PCM (`AudioPcmKind`).
pub type AudioEngine<N> = Engine<AudioPcmKind, N>;

/// Бюджет памяти для пула кадров по умолчанию (8 МиБ).
pub const DEFAULT_POOL_BUDGET_BYTES: usize = 8 * 1024 * 1024;
/// Размер аудиокадра по умолчанию (20 мс стерео при 48 кГц).
pub const DEFAULT_FRAME_SAMPLES: usize = 960 * 2;

/// Профиль слота для настройки пула и кодека.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlotProfile {
    /// Голосовой поток с минимальной задержкой.
    Voice,
    /// Музыкальный поток повышенного качества.
    Music,
}

/// Дескриптор активного медиапотока.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StreamHandle {
    /// Топик потока.
    pub topic: TopicId,
    /// Идентификатор источника.
    pub identity: Identity,
    /// Профиль потока.
    pub profile: SlotProfile,
}

/// Билдер для настройки и создания [`Engine<K, N>`].
#[derive(Debug, Clone, Copy)]
pub struct EngineBuilder<K: EngineKind, N: Node<K>> {
    /// Рабочая частота дискретизации (Гц).
    pub sample_rate: u32,
    /// Размер одного кадра в сэмплах **всего** (интерлив: кадры × каналы).
    pub frame_samples: usize,
    /// Конфигурация каналов движка (по умолчанию стерео, как `DEFAULT_FRAME_SAMPLES`).
    pub channels: Channels,
    /// Количество слотов в создаваемых [`FramePool`] (`>= 1`).
    pub pool_slots: usize,
    _marker: PhantomData<(K, N)>,
}

impl<K: EngineKind, N: Node<K>> Default for EngineBuilder<K, N> {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            frame_samples: DEFAULT_FRAME_SAMPLES,
            channels: Channels::Stereo,
            pool_slots: K::DEFAULT_POOL_SLOTS,
            _marker: PhantomData,
        }
    }
}

impl<K: EngineKind, N: Node<K>> EngineBuilder<K, N> {
    /// Задаёт частоту дискретизации в Гц.
    pub fn sample_rate(mut self, rate: u32) -> Self {
        self.sample_rate = rate;
        self
    }

    /// Задаёт размер одного кадра в сэмплах.
    pub fn frame_samples(mut self, samples: usize) -> Self {
        self.frame_samples = samples;
        self
    }

    /// Задаёт конфигурацию каналов (передаётся узлам в `prepare`).
    pub fn channels(mut self, channels: Channels) -> Self {
        self.channels = channels;
        self
    }

    /// Задаёт количество слотов в пуле (минимум 1).
    pub fn pool_slots(mut self, slots: usize) -> Self {
        self.pool_slots = slots.max(1);
        self
    }

    /// Собирает экземпляр [`Engine<K, N>`] с пустой таблицей маршрутизации.
    pub fn build(self) -> Engine<K, N> {
        let (route_writer, route_reader) = StateHandle::new(RouteTable::new()).split();
        Engine {
            route_writer,
            route_reader,
            nodes: FxHashMap::default(),
            rt: None,
            sample_rate: self.sample_rate,
            frame_samples: self.frame_samples,
            channels: self.channels,
            pool_slots: self.pool_slots,
            _kind: PhantomData,
        }
    }
}

/// Движок `lib_media::engine` для конкретного домена `K: EngineKind`.
pub struct Engine<K: EngineKind, N: Node<K>> {
    route_writer: StateWriter<RouteTable>,
    route_reader: StateReader<RouteTable>,
    nodes: FxHashMap<NodeId, N>,
    /// Канал в RT-поток (разделённый режим). Если `Some`, узлы живут в [`EngineRt`].
    rt: Option<RtLink<N>>,
    sample_rate: u32,
    frame_samples: usize,
    channels: Channels,
    pool_slots: usize,
    _kind: PhantomData<K>,
}

impl<K: EngineKind, N: Node<K>> Engine<K, N> {
    /// Возвращает билдер со значениями по умолчанию.
    pub fn builder() -> EngineBuilder<K, N> {
        EngineBuilder::default()
    }

    /// Создаёт черновик (`draft`) поверх текущей рабочей схемы (`working`).
    ///
    /// Пока не вызван [`Self::apply_draft`], работающее приложение не затрагивается.
    pub fn draft(&self) -> DraftGraph<K, N> {
        self.with_route(DraftGraph::from_working)
    }

    /// Атомарно применяет `draft` к `working` с явным контекстом подготовки `prepare_ctx`.
    pub fn apply_draft_with_ctx(
        &mut self,
        draft: DraftGraph<K, N>,
        prepare_ctx: &K::PrepareCtx,
    ) -> Result<CommitReport, SchemaErrors> {
        let (mut preview, mut pending_nodes, removed_nodes, report) = draft.into_parts();

        // 1. Полная валидация + расчёт топологического порядка `exec_order`.
        preview.validate()?;

        // 2. Подготовка новых узлов на control-потоке (до публикации новой таблицы маршрутов).
        for node in pending_nodes.values_mut() {
            node.prepare(prepare_ctx);
        }

        // 3. Разделённый режим: проверяем место в очереди ДО любых изменений, чтобы отказ
        //    не оставлял схему в промежуточном состоянии.
        let needed = pending_nodes.len() + removed_nodes.len() + 1;
        if let Some(link) = self.rt.as_mut() {
            link.collect_garbage();
            let free = link.tx.free_slots();
            if free < needed {
                return Err(SchemaErrors::from_vec(vec![SchemaError::CommitQueueFull {
                    needed,
                    free,
                }]));
            }
        }

        // 4. Атомарная подмена `working` через `StateWriter` + `ShadowGuard`.
        let mut preview = Some(preview);
        self.route_writer.modify(|route| {
            if let Some(next) = preview.take() {
                *route = next;
            }
        });

        // 5. Синхронизация владельцев `N`.
        if let Some(link) = self.rt.as_mut() {
            // Порядок важен: сначала узлы, затем маршруты, затем удаление — RT применит
            // всё пачкой в начале тика и увидит согласованный граф.
            for (id, node) in pending_nodes {
                let _ = link.tx.try_push(RtMsg::Add(id, node));
            }
            let _ = link
                .tx
                .try_push(RtMsg::SetRoute(self.route_reader.get_arc()));
            for id in removed_nodes {
                let _ = link.tx.try_push(RtMsg::Remove(id));
            }
        } else {
            for id in removed_nodes {
                self.nodes.remove(&id);
            }
            for (id, node) in pending_nodes {
                self.nodes.insert(id, node);
            }
        }

        Ok(report)
    }

    /// Освобождает узлы и таблицы маршрутов, возвращённые RT-потоком (разделённый режим).
    /// Вызывается автоматически из `apply_draft`; можно вызывать и отдельно.
    pub fn collect_garbage(&mut self) -> usize {
        self.rt.as_mut().map_or(0, RtLink::collect_garbage)
    }

    /// Возвращает снимок текущей таблицы маршрутизации.
    #[inline]
    pub fn route_snapshot(&self) -> Arc<RouteTable> {
        self.route_reader.get_arc()
    }

    /// Предоставляет короткий доступ к рабочей `RouteTable` без клонирования `Arc`.
    #[inline]
    pub fn with_route<R>(&self, f: impl FnOnce(&RouteTable) -> R) -> R {
        let guard = self.route_reader.get();
        f(&guard)
    }

    /// Создаёт дополнительный `StateReader<RouteTable>` для наблюдения из других потоков.
    pub fn subscribe_route(&self) -> StateReader<RouteTable> {
        self.route_reader.clone()
    }

    /// Частота дискретизации движка (Гц).
    #[inline]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Конфигурация каналов движка.
    #[inline]
    pub fn channels(&self) -> Channels {
        self.channels
    }

    /// Размер кадра движка в сэмплах.
    #[inline]
    pub fn frame_samples(&self) -> usize {
        self.frame_samples
    }

    /// Количество активных узлов в движке.
    #[inline]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Возвращает мутабельную ссылку на узел по его идентификатору.
    #[inline]
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut N> {
        self.nodes.get_mut(&id)
    }
}

impl<N: Node<AudioPcmKind>> EngineBuilder<AudioPcmKind, N> {
    /// Собирает пару `(Engine, EngineRt)` для работы с RT-потоком.
    ///
    /// * `queue_capacity` — ёмкость очередей control -> RT и RT -> control (округляется до
    ///   степени двойки); одна правка графа занимает `добавленные + удалённые узлы + 1` слотов.
    /// * `max_nodes` — сколько узлов RT-поток может держать без реаллокации хеш-таблицы.
    pub fn build_split(
        self,
        queue_capacity: usize,
        max_nodes: usize,
    ) -> (AudioEngine<N>, EngineRt<N>) {
        let (cmd_tx, cmd_rx) = spsc::channel(queue_capacity);
        let (garbage_tx, garbage_rx) = spsc::channel(queue_capacity);
        let mut engine = self.build();
        engine.rt = Some(RtLink {
            tx: cmd_tx,
            garbage_rx,
        });
        (engine, EngineRt::new(cmd_rx, garbage_tx, max_nodes))
    }
}

impl<N: Node<AudioPcmKind>> AudioEngine<N> {
    /// Атомарно применяет `draft` к `working`, подготавливая узлы с параметрами аудио-движка.
    pub fn apply_draft(
        &mut self,
        draft: DraftGraph<AudioPcmKind, N>,
    ) -> Result<CommitReport, SchemaErrors> {
        let ctx = AudioPrepareCtx {
            sample_rate: self.sample_rate,
            channels: self.channels,
            frame_samples: self.frame_samples,
        };
        self.apply_draft_with_ctx(draft, &ctx)
    }

    /// Создаёт новый [`FramePool`] с настройками аудио-движка (`pool_slots`, `frame_samples`).
    pub fn create_pool(&self) -> FramePool {
        FramePool::new(self.pool_slots, self.frame_samples)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_utils::{alloc::tracker::CountingAllocator, test::target_test};

    #[global_allocator]
    static GLOBAL: CountingAllocator = CountingAllocator;

    enum TestNode {
        Pcm,
        OpusEncOut,
    }

    impl Node<AudioPcmKind> for TestNode {
        fn spec(&self) -> NodeSpec {
            match self {
                TestNode::Pcm => NodeSpec {
                    name: "pcm",
                    inputs: &[PortSpec::PCM_PLAIN],
                    output: Some(PortSpec::PCM_PLAIN),
                    latency_frames: 0,
                },
                TestNode::OpusEncOut => NodeSpec {
                    name: "net_in_enc",
                    inputs: &[],
                    output: Some(PortSpec::OPUS_ENCRYPTED),
                    latency_frames: 0,
                },
            }
        }

        fn process(&mut self, _ctx: &ProcessCtx, _inputs: &[PcmFrame], out: &mut [f32]) {
            out.fill(0.0);
        }
    }

    #[target_test]
    fn apply_draft_applies_nodes_and_routes() {
        let mut engine: AudioEngine<TestNode> = AudioEngine::builder()
            .pool_slots(4)
            .frame_samples(480)
            .build();
        let n1 = NodeId::from_u128(1);
        let n2 = NodeId::from_u128(2);
        let t1 = TopicId::from_u128(10);

        let mut draft = engine.draft();
        draft
            .add_node(n1, TestNode::Pcm, Some(t1))
            .add_node(n2, TestNode::Pcm, None)
            .subscribe_created(n2, 0);

        let report = engine.apply_draft(draft).expect("draft must succeed");
        assert_eq!(report.created, 2);
        assert_eq!(report.skipped, 0);
        assert_eq!(engine.node_count(), 2);

        let route = engine.route_snapshot();
        assert_eq!(route.topic_of.get(&n1), Some(&t1));
        assert_eq!(route.subs_of.get(&n2), Some(&vec![t1]));
        assert_eq!(route.exec_order.len(), 2);
    }

    #[target_test]
    fn apply_draft_rejects_cycle_and_keeps_working() {
        let mut engine: AudioEngine<TestNode> = AudioEngine::builder().build();
        let a = NodeId::from_u128(1);
        let b = NodeId::from_u128(2);
        let ta = TopicId::from_u128(10);
        let tb = TopicId::from_u128(20);

        let mut initial = engine.draft();
        initial
            .add_node(a, TestNode::Pcm, Some(ta))
            .add_node(b, TestNode::Pcm, Some(tb))
            .subscribe(b, ta);
        engine.apply_draft(initial).expect("initial draft ok");

        let mut cycle = engine.draft();
        cycle.subscribe(a, tb);
        let errs = engine
            .apply_draft(cycle)
            .expect_err("cycle must be rejected");
        assert!(errs.contains(&SchemaError::CycleDetected));

        let route = engine.route_snapshot();
        assert!(route.is_acyclic());
        assert_eq!(route.subs_of.get(&a).map(Vec::len), Some(0));
    }

    #[target_test]
    fn draft_rejects_invalid_port_without_breaking_working() {
        let mut engine: AudioEngine<TestNode> = AudioEngine::builder().build();
        let working_node = NodeId::from_u128(1);
        let working_topic = TopicId::from_u128(10);

        let mut init = engine.draft();
        init.add_node(working_node, TestNode::Pcm, Some(working_topic));
        engine.apply_draft(init).expect("valid working draft");

        let net_in = NodeId::from_u128(2);
        let mix = NodeId::from_u128(3);
        let t_enc = TopicId::from_u128(20);

        let mut bad_draft = engine.draft();
        bad_draft
            .add_node(net_in, TestNode::OpusEncOut, Some(t_enc))
            .add_node(mix, TestNode::Pcm, None)
            .subscribe(mix, t_enc);

        let errs = engine
            .apply_draft(bad_draft)
            .expect_err("encrypted opus into pcm must fail");
        assert!(errs.contains(&SchemaError::IncompatiblePort {
            subscriber: mix,
            topic: t_enc,
            expected: PortSpec::PCM_PLAIN,
            actual: PortSpec::OPUS_ENCRYPTED,
        }));

        assert_eq!(engine.node_count(), 1);
        let working = engine.route_snapshot();
        assert!(working.topic_of.contains_key(&working_node));
        assert!(!working.topic_of.contains_key(&net_in));
    }
}
