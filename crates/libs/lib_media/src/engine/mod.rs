//! Real-time медиа-движок `lib_media::engine` со статической диспатчеризацией.
//!
//! Особенности архитектуры:
//! - Нет `Box<dyn Node>` и vtable — все узлы задаются конкретным типом `N: Node`.
//! - Атомарное обновление маршрутов через `lib_protocol::state::StateWriter`/`StateReader`.
//! - Транзакционные правки схемы через [`Engine::draft`] и [`Engine::apply_draft`]
//!   с полной проверкой типов портов (`PortSpec`), флага шифрования и ацикличности.

pub mod bus;
pub mod capture;
pub mod describe;
pub mod frame;
pub mod graph;
pub mod node;
pub mod playback;
pub mod route;
pub mod sim_clock;

use std::marker::PhantomData;
use std::sync::Arc;

use lib_protocol::Identity;
use lib_protocol::state::{StateHandle, StateReader, StateWriter};
use rustc_hash::FxHashMap;
use vibraudio::core::Channels;

pub use bus::{
    AUDIO_CHANNEL_CAPACITY, AUDIO_OVERFLOW_POLICY, CMD_CHANNEL_CAPACITY, CMD_OVERFLOW_POLICY,
    NodeId, Subscription, SubscriptionTarget, TopicId,
};
pub use capture::CaptureSource;
pub use frame::{FramePool, PcmFrame, PooledSamples};
pub use graph::{CommitReport, DraftGraph};
pub use node::{Node, NodeSpec, ParamId, PrepareCtx, ProcessCtx};
pub use playback::PlaybackSink;
pub use route::{MediaKind, PortSpec, RouteTable, SchemaError};
pub use sim_clock::SimClock;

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

/// Билдер для настройки и создания [`Engine<N>`].
#[derive(Debug, Clone, Copy)]
pub struct EngineBuilder<N: Node> {
    /// Рабочая частота дискретизации (Гц).
    pub sample_rate: u32,
    /// Размер одного кадра в сэмплах.
    pub frame_samples: usize,
    /// Количество слотов в создаваемых [`FramePool`] (`1..=64`).
    pub pool_slots: usize,
    _marker: PhantomData<N>,
}

impl<N: Node> Default for EngineBuilder<N> {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            frame_samples: DEFAULT_FRAME_SAMPLES,
            pool_slots: 16,
            _marker: PhantomData,
        }
    }
}

impl<N: Node> EngineBuilder<N> {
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

    /// Задаёт количество слотов в пуле (ограничивается диапазоном `1..=64`).
    pub fn pool_slots(mut self, slots: usize) -> Self {
        self.pool_slots = slots.clamp(1, 64);
        self
    }

    /// Собирает экземпляр [`Engine<N>`] с пустой таблицей маршрутизации.
    pub fn build(self) -> Engine<N> {
        let (route_writer, route_reader) = StateHandle::new(RouteTable::new()).split();
        Engine {
            route_writer,
            route_reader,
            nodes: FxHashMap::default(),
            sample_rate: self.sample_rate,
            frame_samples: self.frame_samples,
            pool_slots: self.pool_slots,
        }
    }
}

/// Движок `lib_media::engine` со статической диспатчеризацией узлов `N: Node`.
pub struct Engine<N: Node> {
    route_writer: StateWriter<RouteTable>,
    route_reader: StateReader<RouteTable>,
    nodes: FxHashMap<NodeId, N>,
    sample_rate: u32,
    frame_samples: usize,
    pool_slots: usize,
}

impl<N: Node> Engine<N> {
    /// Возвращает билдер со значениями по умолчанию.
    pub fn builder() -> EngineBuilder<N> {
        EngineBuilder::default()
    }

    /// Создаёт черновик (`draft`) поверх текущей рабочей схемы (`working`).
    ///
    /// Пока не вызван [`Self::apply_draft`], работающее приложение не затрагивается.
    pub fn draft(&self) -> DraftGraph<N> {
        self.with_route(DraftGraph::from_working)
    }

    /// Атомарно применяет `draft` к `working`.
    ///
    /// Перед подменой выполняет полную валидацию (циклы, типы портов, шифрование),
    /// пересчитывает `exec_order` и вызывает [`Node::prepare`] для всех новых узлов.
    /// При любой ошибке рабочая схема и узлы остаются без изменений.
    pub fn apply_draft(&mut self, draft: DraftGraph<N>) -> Result<CommitReport, Vec<SchemaError>> {
        let (mut preview, mut pending_nodes, removed_nodes, report) = draft.into_parts();

        // 1. Полная валидация + расчёт топологического порядка `exec_order`.
        preview.validate()?;

        // 2. Подготовка новых узлов на control-потоке (до публикации новой таблицы маршрутов).
        let prepare_ctx = PrepareCtx {
            sample_rate: self.sample_rate,
            channels: Channels::Mono,
            frame_samples: self.frame_samples,
        };
        for node in pending_nodes.values_mut() {
            node.prepare(&prepare_ctx);
        }

        // 3. Атомарная подмена `working` через `StateWriter` + `ShadowGuard`.
        let mut preview = Some(preview);
        self.route_writer.modify(|route| {
            if let Some(next) = preview.take() {
                *route = next;
            }
        });

        // 4. Синхронизация владельцев `N`.
        for id in removed_nodes {
            self.nodes.remove(&id);
        }
        for (id, node) in pending_nodes {
            self.nodes.insert(id, node);
        }

        Ok(report)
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

    /// Создаёт новый [`FramePool`] с настройками движка (`pool_slots`, `frame_samples`).
    pub fn create_pool(&self) -> FramePool {
        FramePool::new(self.pool_slots, self.frame_samples)
    }

    /// Частота дискретизации движка (Гц).
    #[inline]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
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

#[cfg(test)]
mod tests {
    use super::*;

    enum TestNode {
        Pcm,
        OpusEncOut,
    }

    impl Node for TestNode {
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

    #[test]
    fn apply_draft_applies_nodes_and_routes() {
        let mut engine: Engine<TestNode> =
            Engine::builder().pool_slots(4).frame_samples(480).build();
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

    #[test]
    fn apply_draft_rejects_cycle_and_keeps_working() {
        let mut engine: Engine<TestNode> = Engine::builder().build();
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

    #[test]
    fn draft_rejects_invalid_port_without_breaking_working() {
        let mut engine: Engine<TestNode> = Engine::builder().build();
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
