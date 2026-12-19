//! Черновик изменений графа (`DraftGraph<K, N>`).
//!
//! Позволяет вносить пакет изменений поверх копии рабочей `RouteTable` (`preview`),
//! валидировать схему через [`DraftGraph::validate`] и атомарно применять её
//! в [`crate::engine::Engine::apply_draft`].

use std::collections::VecDeque;
use std::marker::PhantomData;

use lib_bus::OverflowPolicy;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::engine::SchemaErrors;

use super::bus::{NodeId, Subscription, SubscriptionTarget, TopicId};
use super::kind::EngineKind;
use super::node::Node;
use super::route::RouteTable;

/// Отчёт о количестве операций, применённых при обновлении графа.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitReport {
    /// Количество созданных узлов.
    pub created: usize,
    /// Количество успешно применённых операций.
    pub applied: usize,
    /// Количество пропущенных операций (например, удаление несуществующего узла).
    pub skipped: usize,
}

/// Черновик изменений схемы (аналог staging area в Git).
///
/// Параметризован по `K: EngineKind`, поэтому в `AudioEngine` физически нельзя
/// положить узел от `VideoEngine` — это отсекается компилятором.
pub struct DraftGraph<K: EngineKind, N: Node<K>> {
    preview: RouteTable,
    pending_nodes: FxHashMap<NodeId, N>,
    removed_nodes: FxHashSet<NodeId>,
    created_topics: Vec<Option<TopicId>>,
    report: CommitReport,
    _kind: PhantomData<K>,
}

impl<K: EngineKind, N: Node<K>> DraftGraph<K, N> {
    /// Создаёт черновик на основе текущей рабочей таблицы маршрутизации.
    pub fn from_working(working: &RouteTable) -> Self {
        Self {
            preview: working.clone(),
            pending_nodes: FxHashMap::default(),
            removed_nodes: FxHashSet::default(),
            created_topics: Vec::new(),
            report: CommitReport::default(),
            _kind: PhantomData,
        }
    }

    /// Проверяет текущее состояние черновика и пересчитывает `exec_order`.
    pub fn validate(&mut self) -> Result<(), SchemaErrors> {
        self.preview.validate()
    }

    /// Возвращает ссылку на предварительную `RouteTable` (для UI, diff или `describe()`).
    #[inline]
    pub fn preview_route(&self) -> &RouteTable {
        &self.preview
    }

    /// Возвращает текущий отчёт о накопленных операциях.
    #[inline]
    pub fn report(&self) -> &CommitReport {
        &self.report
    }

    /// Добавляет узел в черновик и регистрирует его порты в `preview`.
    pub fn add_node(&mut self, id: NodeId, node: N, out_topic: Option<TopicId>) -> &mut Self {
        let spec = node.spec();
        self.preview
            .register_node_with_ports(id, out_topic, spec.output, spec.inputs);
        self.created_topics.push(out_topic);
        self.removed_nodes.remove(&id);
        self.pending_nodes.insert(id, node);
        self.report.created += 1;
        self.report.applied += 1;
        self
    }

    /// Подписывает узел `subscriber` на топик `topic` с дефолтной политикой `K: EngineKind`.
    /// Регистрирует внешний источник: топик, кадры которого подаёт вызывающий код через
    /// `external_inputs` (например, захват с микрофона). Узла `N` для него нет.
    pub fn add_external_source(
        &mut self,
        id: NodeId,
        topic: TopicId,
        port: super::route::PortSpec,
    ) -> &mut Self {
        self.preview
            .register_node_with_ports(id, Some(topic), Some(port), &[]);
        self.created_topics.push(Some(topic));
        self.report.created += 1;
        self.report.applied += 1;
        self
    }

    /// Задаёт идентификатор, который получат выходные кадры узла (`PcmFrame::identity`).
    pub fn set_identity(&mut self, node: NodeId, identity: lib_protocol::Identity) -> &mut Self {
        self.preview.set_identity(node, identity);
        self.report.applied += 1;
        self
    }

    pub fn subscribe(&mut self, subscriber: NodeId, topic: TopicId) -> &mut Self {
        self.preview.add_subscription(Subscription {
            subscriber,
            target: SubscriptionTarget::Topic(topic),
            policy: K::OVERFLOW_POLICY,
            capacity: K::CHANNEL_CAPACITY,
        });
        self.report.applied += 1;
        self
    }

    /// Подписывает узел `subscriber` на топик `topic` с явной политикой переполнения и ёмкостью.
    pub fn subscribe_with_policy(
        &mut self,
        subscriber: NodeId,
        topic: TopicId,
        policy: OverflowPolicy,
        capacity: usize,
    ) -> &mut Self {
        self.preview.add_subscription(Subscription {
            subscriber,
            target: SubscriptionTarget::Topic(topic),
            policy,
            capacity,
        });
        self.report.applied += 1;
        self
    }

    /// Подписывает узел на выходной топик `kth`-го узла, добавленного в этом же черновике.
    pub fn subscribe_created(&mut self, subscriber: NodeId, kth: usize) -> &mut Self {
        match self.created_topics.get(kth).copied().flatten() {
            Some(topic) => {
                self.preview.add_subscription(Subscription {
                    subscriber,
                    target: SubscriptionTarget::Topic(topic),
                    policy: K::OVERFLOW_POLICY,
                    capacity: K::CHANNEL_CAPACITY,
                });
                self.report.applied += 1;
            }
            None => {
                self.report.skipped += 1;
            }
        }
        self
    }

    /// Отписывает узел `subscriber` от топика `topic`.
    pub fn unsubscribe(&mut self, subscriber: NodeId, topic: TopicId) -> &mut Self {
        if self.preview.remove_subscription(subscriber, topic) {
            self.report.applied += 1;
        } else {
            self.report.skipped += 1;
        }
        self
    }

    /// Удаляет узел из черновика (корректно обрабатывает удаление ещё не закоммиченного узла).
    pub fn remove_node(&mut self, id: NodeId) -> &mut Self {
        let existed_in_pending = self.pending_nodes.remove(&id).is_some();
        let existed_in_route =
            self.preview.subs_of.contains_key(&id) || self.preview.topic_of.contains_key(&id);

        if existed_in_route {
            self.preview.remove_node(id);
            if !existed_in_pending {
                self.removed_nodes.insert(id);
            }
            self.report.applied += 1;
        } else if existed_in_pending {
            self.report.applied += 1;
        } else {
            self.report.skipped += 1;
        }
        self
    }

    /// Удаляет узел `root` и все узлы, достижимые от него по исходящим подпискам.
    pub fn clear_subgraph(&mut self, root: NodeId) -> &mut Self {
        let to_remove = collect_subgraph(&self.preview, root);
        if to_remove.is_empty() {
            self.report.skipped += 1;
        } else {
            for id in to_remove {
                self.remove_node(id);
            }
        }
        self
    }

    /// Разбирает черновик на составные части для применения в `Engine::apply_draft`.
    pub fn into_parts(
        self,
    ) -> (
        RouteTable,
        FxHashMap<NodeId, N>,
        FxHashSet<NodeId>,
        CommitReport,
    ) {
        (
            self.preview,
            self.pending_nodes,
            self.removed_nodes,
            self.report,
        )
    }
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
