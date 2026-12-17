use std::collections::VecDeque;

use lib_bus::OverflowPolicy;
use rustc_hash::FxHashSet;

use super::bus::{NodeId, Subscription, SubscriptionTarget, TopicId};
use super::node::Node;
use super::route::{RouteTable, SchemaError};

/// Операция изменения графа, накапливаемая в `GraphEditor<N>` / `DraftGraph<N>`.
pub enum GraphOp<N: Node> {
    AddNode {
        id: NodeId,
        node: N,
        out_topic: Option<TopicId>,
    },
    Subscribe {
        subscriber: NodeId,
        topic: TopicId,
        policy: OverflowPolicy,
        capacity: usize,
    },
    /// Поздний резолв топика, созданного `k`-й операцией `AddNode` в этом же пакете.
    SubscribeCreated {
        subscriber: NodeId,
        kth: usize,
        policy: OverflowPolicy,
        capacity: usize,
    },
    RemoveNode {
        id: NodeId,
    },
    /// Удаляет корень и все узлы, зависящие от него (подграф).
    ClearSubgraph {
        root: NodeId,
    },
}

/// Отчёт о применении пакета операций.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitReport {
    pub created: usize,
    pub applied: usize,
    pub skipped: usize,
}

/// Черновик изменений схемы (аналог staging area в git).
/// Работает с копией `RouteTable` (`preview`) и накопленными операциями,
/// не затрагивая работающий `Engine` до явного вызова `apply_draft()`.
pub struct DraftGraph<N: Node> {
    preview: RouteTable,
    ops: Vec<GraphOp<N>>,
    report: CommitReport,
    created_topics: Vec<Option<TopicId>>,
    removed_nodes: Vec<NodeId>,
}

impl<N: Node> DraftGraph<N> {
    pub fn from_working(working: &RouteTable) -> Self {
        Self {
            preview: working.clone(),
            ops: Vec::new(),
            report: CommitReport::default(),
            created_topics: Vec::new(),
            removed_nodes: Vec::new(),
        }
    }

    /// Проверяет текущее состояние черновика, не применяя его к приложению.
    pub fn validate(&self) -> Result<(), Vec<SchemaError>> {
        self.preview.validate()
    }

    /// Предпросмотр схемы (для UI / `describe()` / diff перед применением).
    #[inline]
    pub fn preview_route(&self) -> &RouteTable {
        &self.preview
    }

    #[inline]
    pub fn report(&self) -> &CommitReport {
        &self.report
    }

    pub fn add_node(&mut self, id: NodeId, node: N, out_topic: Option<TopicId>) -> &mut Self {
        let spec = node.spec();
        self.preview
            .register_node_with_ports(id, out_topic, spec.output, spec.inputs);
        self.created_topics.push(out_topic);
        self.report.created += 1;
        self.report.applied += 1;
        self.ops.push(GraphOp::AddNode {
            id,
            node,
            out_topic,
        });
        self
    }

    pub fn subscribe(&mut self, subscriber: NodeId, topic: TopicId) -> &mut Self {
        let sub = Subscription::audio(subscriber, topic);
        self.preview.add_subscription(sub);
        self.report.applied += 1;
        self.ops.push(GraphOp::Subscribe {
            subscriber,
            topic,
            policy: sub.policy,
            capacity: sub.capacity,
        });
        self
    }

    pub fn subscribe_with_policy(
        &mut self,
        subscriber: NodeId,
        topic: TopicId,
        policy: OverflowPolicy,
        capacity: usize,
    ) -> &mut Self {
        let sub = Subscription {
            subscriber,
            target: SubscriptionTarget::Topic(topic),
            policy,
            capacity,
        };
        self.preview.add_subscription(sub);
        self.report.applied += 1;
        self.ops.push(GraphOp::Subscribe {
            subscriber,
            topic,
            policy,
            capacity,
        });
        self
    }

    pub fn subscribe_created(&mut self, subscriber: NodeId, kth: usize) -> &mut Self {
        let sub = Subscription::audio_created(subscriber, kth);
        match self.created_topics.get(kth).copied().flatten() {
            Some(topic) => {
                self.preview.add_subscription(Subscription {
                    subscriber,
                    target: SubscriptionTarget::Topic(topic),
                    policy: sub.policy,
                    capacity: sub.capacity,
                });
                self.report.applied += 1;
            }
            None => {
                self.report.skipped += 1;
            }
        }
        self.ops.push(GraphOp::SubscribeCreated {
            subscriber,
            kth,
            policy: sub.policy,
            capacity: sub.capacity,
        });
        self
    }

    pub fn remove_node(&mut self, id: NodeId) -> &mut Self {
        if self.preview.subs_of.contains_key(&id) || self.preview.topic_of.contains_key(&id) {
            self.preview.remove_node(id);
            self.removed_nodes.push(id);
            self.report.applied += 1;
        } else {
            self.report.skipped += 1;
        }
        self.ops.push(GraphOp::RemoveNode { id });
        self
    }

    pub fn clear_subgraph(&mut self, root: NodeId) -> &mut Self {
        let to_remove = collect_subgraph(&self.preview, root);
        if to_remove.is_empty() {
            self.report.skipped += 1;
        } else {
            for id in to_remove {
                self.preview.remove_node(id);
                self.removed_nodes.push(id);
            }
            self.report.applied += 1;
        }
        self.ops.push(GraphOp::ClearSubgraph { root });
        self
    }

    pub fn into_parts(self) -> (RouteTable, Vec<GraphOp<N>>, Vec<NodeId>, CommitReport) {
        (self.preview, self.ops, self.removed_nodes, self.report)
    }
}

/// Строитель пакета изменений графа (используется только вне RT-потока).
pub struct GraphEditor<N: Node> {
    ops: Vec<GraphOp<N>>,
}

impl<N: Node> Default for GraphEditor<N> {
    fn default() -> Self {
        Self { ops: Vec::new() }
    }
}

impl<N: Node> GraphEditor<N> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_node(&mut self, id: NodeId, node: N, out_topic: Option<TopicId>) -> &mut Self {
        self.ops.push(GraphOp::AddNode {
            id,
            node,
            out_topic,
        });
        self
    }

    pub fn subscribe(&mut self, subscriber: NodeId, topic: TopicId) -> &mut Self {
        let sub = Subscription::audio(subscriber, topic);
        self.ops.push(GraphOp::Subscribe {
            subscriber,
            topic,
            policy: sub.policy,
            capacity: sub.capacity,
        });
        self
    }

    pub fn subscribe_with_policy(
        &mut self,
        subscriber: NodeId,
        topic: TopicId,
        policy: OverflowPolicy,
        capacity: usize,
    ) -> &mut Self {
        self.ops.push(GraphOp::Subscribe {
            subscriber,
            topic,
            policy,
            capacity,
        });
        self
    }

    pub fn subscribe_created(&mut self, subscriber: NodeId, kth: usize) -> &mut Self {
        let sub = Subscription::audio_created(subscriber, kth);
        self.ops.push(GraphOp::SubscribeCreated {
            subscriber,
            kth,
            policy: sub.policy,
            capacity: sub.capacity,
        });
        self
    }

    pub fn remove_node(&mut self, id: NodeId) -> &mut Self {
        self.ops.push(GraphOp::RemoveNode { id });
        self
    }

    pub fn clear_subgraph(&mut self, root: NodeId) -> &mut Self {
        self.ops.push(GraphOp::ClearSubgraph { root });
        self
    }

    pub fn into_ops(self) -> Vec<GraphOp<N>> {
        self.ops
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    pub fn len(&self) -> usize {
        self.ops.len()
    }
}

/// Применяет пакет операций к shadow-копии `RouteTable`.
pub fn apply_ops_to_route<N: Node>(
    route: &mut RouteTable,
    ops: Vec<GraphOp<N>>,
) -> (CommitReport, Vec<(NodeId, N)>, Vec<NodeId>) {
    let mut report = CommitReport::default();
    let mut created_topics: Vec<Option<TopicId>> = Vec::new();
    let mut added_nodes: Vec<(NodeId, N)> = Vec::new();
    let mut removed_nodes: Vec<NodeId> = Vec::new();

    for op in ops {
        match op {
            GraphOp::AddNode {
                id,
                node,
                out_topic,
            } => {
                let spec = node.spec();
                route.register_node_with_ports(id, out_topic, spec.output, spec.inputs);
                created_topics.push(out_topic);
                added_nodes.push((id, node));
                report.created += 1;
                report.applied += 1;
            }
            GraphOp::Subscribe {
                subscriber,
                topic,
                policy,
                capacity,
            } => {
                if route.topics.contains_key(&topic) {
                    route.add_subscription(Subscription {
                        subscriber,
                        target: SubscriptionTarget::Topic(topic),
                        policy,
                        capacity,
                    });
                    report.applied += 1;
                } else {
                    report.skipped += 1;
                }
            }
            GraphOp::SubscribeCreated {
                subscriber,
                kth,
                policy,
                capacity,
            } => match created_topics.get(kth).copied().flatten() {
                Some(topic) => {
                    route.add_subscription(Subscription {
                        subscriber,
                        target: SubscriptionTarget::Topic(topic),
                        policy,
                        capacity,
                    });
                    report.applied += 1;
                }
                None => {
                    report.skipped += 1;
                }
            },
            GraphOp::RemoveNode { id } => {
                if route.subs_of.contains_key(&id) || route.topic_of.contains_key(&id) {
                    route.remove_node(id);
                    removed_nodes.push(id);
                    report.applied += 1;
                } else {
                    report.skipped += 1;
                }
            }
            GraphOp::ClearSubgraph { root } => {
                let to_remove = collect_subgraph(route, root);
                if to_remove.is_empty() {
                    report.skipped += 1;
                } else {
                    for id in to_remove {
                        route.remove_node(id);
                        removed_nodes.push(id);
                    }
                    report.applied += 1;
                }
            }
        }
    }

    (report, added_nodes, removed_nodes)
}

fn collect_subgraph(route: &RouteTable, root: NodeId) -> Vec<NodeId> {
    if !route.subs_of.contains_key(&root) && !route.topic_of.contains_key(&root) {
        return Vec::new();
    }

    let mut visited = FxHashSet::default();
    let mut queue = VecDeque::new();
    visited.insert(root);
    queue.push_back(root);

    while let Some(node) = queue.pop_front() {
        if let Some(&topic) = route.topic_of.get(&node) {
            if let Some(subs) = route.topics.get(&topic) {
                for sub in subs {
                    if visited.insert(sub.subscriber) {
                        queue.push_back(sub.subscriber);
                    }
                }
            }
        }
    }

    visited.into_iter().collect()
}
