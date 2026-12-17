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

pub use bus::{
    AUDIO_CHANNEL_CAPACITY, AUDIO_OVERFLOW_POLICY, CMD_CHANNEL_CAPACITY, CMD_OVERFLOW_POLICY,
    NodeId, Subscription, SubscriptionTarget, TopicId,
};
pub use capture::CaptureSource;
pub use frame::{FramePool, PcmFrame, PooledSamples};
pub use graph::{CommitReport, DraftGraph, GraphEditor, GraphOp, apply_ops_to_route};
pub use node::{Node, NodeSpec, ParamId, PrepareCtx, ProcessCtx};
pub use playback::PlaybackSink;
pub use route::{MediaKind, PortSpec, RouteTable, SchemaError};
pub use sim_clock::SimClock;

pub const DEFAULT_POOL_BUDGET_BYTES: usize = 8 * 1024 * 1024;
pub const DEFAULT_FRAME_SAMPLES: usize = 960 * 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlotProfile {
    Voice,
    Music,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StreamHandle {
    pub topic: TopicId,
    pub identity: Identity,
    pub profile: SlotProfile,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitError {
    CycleDetected,
    RejectedByPredicate,
}

#[derive(Debug, Clone, Copy)]
pub struct EngineBuilder<N: Node> {
    pub sample_rate: u32,
    pub frame_samples: usize,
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
    pub fn sample_rate(mut self, rate: u32) -> Self {
        self.sample_rate = rate;
        self
    }

    pub fn frame_samples(mut self, samples: usize) -> Self {
        self.frame_samples = samples;
        self
    }

    pub fn pool_slots(mut self, slots: usize) -> Self {
        self.pool_slots = slots.clamp(1, 64);
        self
    }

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
/// Без `Box<dyn Node>` и без vtable.
pub struct Engine<N: Node> {
    route_writer: StateWriter<RouteTable>,
    route_reader: StateReader<RouteTable>,
    nodes: FxHashMap<NodeId, N>,
    sample_rate: u32,
    frame_samples: usize,
    pool_slots: usize,
}

impl<N: Node> Engine<N> {
    pub fn builder() -> EngineBuilder<N> {
        EngineBuilder::default()
    }

    pub fn edit(&self) -> GraphEditor<N> {
        GraphEditor::new()
    }

    /// Создаёт черновик (`draft`) поверх текущей рабочей схемы (`working`).
    /// Пока не вызван `apply_draft()`, работающее приложение не затрагивается.
    pub fn draft(&self) -> DraftGraph<N> {
        self.with_route(DraftGraph::from_working)
    }

    /// Атомарно применяет `draft` к `working` (аналог `git apply`).
    /// Если схема невалидна — `working` и `self.nodes` остаются без изменений.
    pub fn apply_draft(&mut self, draft: DraftGraph<N>) -> Result<CommitReport, Vec<SchemaError>> {
        let (preview, ops, removed_nodes, report) = draft.into_parts();

        // 1. Валидируем черновик целиком (без мутации `working`).
        preview.validate()?;

        // 2. Атомарно подменяем `working` через `StateWriter` + `ShadowGuard`.
        let mut preview = Some(preview);
        self.route_writer.modify(|route| {
            if let Some(next) = preview.take() {
                *route = next;
            }
        });

        // 3. Синхронизируем владельцев `N` только после успешной подмены маршрутов.
        for id in removed_nodes {
            self.nodes.remove(&id);
        }
        for op in ops {
            if let GraphOp::AddNode { id, node, .. } = op {
                self.nodes.insert(id, node);
            }
        }

        Ok(report)
    }

    pub fn commit(&mut self, editor: GraphEditor<N>) -> Result<CommitReport, CommitError> {
        self.commit_if(editor, |_| true)
    }

    pub fn commit_if<F>(
        &mut self,
        editor: GraphEditor<N>,
        predicate: F,
    ) -> Result<CommitReport, CommitError>
    where
        F: FnOnce(&RouteTable) -> bool,
    {
        let mut ops = Some(editor.into_ops());
        let mut predicate = Some(predicate);
        let mut report = CommitReport::default();
        let mut added_nodes: Vec<(NodeId, N)> = Vec::new();
        let mut removed_nodes: Vec<NodeId> = Vec::new();
        let mut err: Option<CommitError> = None;

        let committed = self.route_writer.modify_if(|route| {
            let Some(ops) = ops.take() else {
                return false;
            };
            let (r, added, removed) = apply_ops_to_route(route, ops);
            route.normalize();

            if !route.is_acyclic() {
                err = Some(CommitError::CycleDetected);
                return false;
            }
            if let Some(pred) = predicate.take() {
                if !pred(route) {
                    err = Some(CommitError::RejectedByPredicate);
                    return false;
                }
            }

            report = r;
            added_nodes = added;
            removed_nodes = removed;
            true
        });

        if !committed {
            return Err(err.unwrap_or(CommitError::RejectedByPredicate));
        }

        for (id, node) in added_nodes {
            self.nodes.insert(id, node);
        }
        for id in removed_nodes {
            self.nodes.remove(&id);
        }

        Ok(report)
    }

    /// Снимок таблицы маршрутизации (сразу отпускает read-lock `watch`).
    #[inline]
    pub fn route_snapshot(&self) -> Arc<RouteTable> {
        self.route_reader.get_arc()
    }

    /// Короткий доступ к таблице маршрутизации на RT-пути без клона `Arc`.
    #[inline]
    pub fn with_route<R>(&self, f: impl FnOnce(&RouteTable) -> R) -> R {
        let guard = self.route_reader.get();
        f(&guard)
    }

    pub fn subscribe_route(&self) -> StateReader<RouteTable> {
        self.route_reader.clone()
    }

    pub fn create_pool(&self) -> FramePool {
        FramePool::new(self.pool_slots, self.frame_samples)
    }

    #[inline]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    #[inline]
    pub fn frame_samples(&self) -> usize {
        self.frame_samples
    }

    #[inline]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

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
    fn commit_applies_nodes_and_routes() {
        let mut engine: Engine<TestNode> =
            Engine::builder().pool_slots(4).frame_samples(480).build();
        let n1 = NodeId::from_u128(1);
        let n2 = NodeId::from_u128(2);
        let t1 = TopicId::from_u128(10);

        let mut editor = engine.edit();
        editor
            .add_node(n1, TestNode::Pcm, Some(t1))
            .add_node(n2, TestNode::Pcm, None)
            .subscribe_created(n2, 0);

        let report = engine.commit(editor).expect("commit must succeed");
        assert_eq!(report.created, 2);
        assert_eq!(report.skipped, 0);
        assert_eq!(engine.node_count(), 2);

        let route = engine.route_snapshot();
        assert_eq!(route.topic_of.get(&n1), Some(&t1));
        assert_eq!(route.subs_of.get(&n2), Some(&vec![t1]));
    }

    #[test]
    fn commit_rejects_cycle_and_rolls_back_route_and_nodes() {
        let mut engine: Engine<TestNode> = Engine::builder().build();
        let a = NodeId::from_u128(1);
        let b = NodeId::from_u128(2);
        let ta = TopicId::from_u128(10);
        let tb = TopicId::from_u128(20);

        let mut initial = engine.edit();
        initial
            .add_node(a, TestNode::Pcm, Some(ta))
            .add_node(b, TestNode::Pcm, Some(tb))
            .subscribe(b, ta);
        engine.commit(initial).expect("initial commit ok");

        let mut cycle = engine.edit();
        cycle.subscribe(a, tb);
        let err = engine.commit(cycle).expect_err("cycle must be rejected");
        assert_eq!(err, CommitError::CycleDetected);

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

        // Working-версия осталась нетронутой.
        assert_eq!(engine.node_count(), 1);
        let working = engine.route_snapshot();
        assert!(working.topic_of.contains_key(&working_node));
        assert!(!working.topic_of.contains_key(&net_in));
    }
}
