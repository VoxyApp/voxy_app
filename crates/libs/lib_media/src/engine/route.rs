//! Таблица маршрутизации (`RouteTable`), спецификации портов (`PortSpec`) и валидация схемы.
//!
//! Вся проверка типов портов, флага шифрования и ацикличности выполняется
//! исключительно на control-потоке при вызове [`RouteTable::validate`].
//! Результат топологической сортировки сохраняется в [`RouteTable::exec_order`],
//! чтобы RT-поток мог просто итерироваться по готовому срезу `&[NodeId]`.

use lib_protocol::Identity;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::engine::{SchemaError, SchemaErrors};

use super::bus::{NodeId, Subscription, TopicId};

/// Открытый идентификатор типа данных на порту (аналог `ComponentType` в `voxy_dock`).
///
/// Позволяет добавлять новые типы (видео, фото, файлы, телеметрия) без правок в `RouteTable`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DataType(pub &'static str);

impl DataType {
    /// Несжатый PCM (`PcmFrame`).
    pub const AUDIO_PCM: Self = Self("audio.pcm");
    /// Сжатый аудиокадр Opus.
    pub const AUDIO_OPUS: Self = Self("audio.opus");
    /// Видеокадр.
    pub const VIDEO_FRAME: Self = Self("video.frame");
    /// Чанк файла.
    pub const FILE_CHUNK: Self = Self("file.chunk");
    /// Телеметрия / метрики сигнала (например, RMS или VAD).
    pub const METRICS: Self = Self("meta.metrics");
    /// Управляющие команды.
    pub const COMMAND: Self = Self("meta.command");
}

/// Битовая маска свойств данных на порту (1 байт, до 8 флагов без поломки API).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct PortFlags(pub u8);

impl PortFlags {
    /// Открытые данные без дополнительных флагов.
    pub const NONE: Self = Self(0);
    /// Данные на порту зашифрованы (требуется `Decrypt`-узел перед открытым входом).
    pub const ENCRYPTED: Self = Self(1 << 0);
    /// Поток без потерь (например, файлы или надёжный канал).
    pub const LOSSLESS: Self = Self(1 << 1);
    /// Гарантируется строгий порядок доставки кадров/пакетов.
    pub const ORDERED: Self = Self(1 << 2);
    // Свободные биты: 1 << 3 .. 1 << 7

    #[inline]
    pub const fn empty() -> Self {
        Self::NONE
    }

    #[inline]
    pub const fn is_encrypted(self) -> bool {
        self.contains(Self::ENCRYPTED)
    }

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Спецификация порта с явной пометкой шифрования.
///
/// Гарантирует, что зашифрованный поток нельзя случайно подключить к узлу,
/// ожидающему открытые данные, без явного `Decrypt`-узла между ними.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PortSpec {
    /// Тип данных на порту.
    pub ty: DataType,
    /// Битовая маска свойств потока (шифрование, порядок, без потерь и т.д.).
    pub flags: PortFlags,
}

impl PortSpec {
    /// Открытый порт заданного типа данных.
    pub const fn plain(ty: DataType) -> Self {
        Self {
            ty,
            flags: PortFlags::NONE,
        }
    }

    /// Зашифрованный порт заданного типа данных.
    pub const fn encrypted(ty: DataType) -> Self {
        Self {
            ty,
            flags: PortFlags::ENCRYPTED,
        }
    }

    pub const fn with_flags(ty: DataType, flags: PortFlags) -> Self {
        Self { ty, flags }
    }

    /// Открытый несжатый PCM.
    pub const PCM_PLAIN: Self = Self::plain(DataType::AUDIO_PCM);
    /// Открытый сжатый Opus.
    pub const OPUS_PLAIN: Self = Self::plain(DataType::AUDIO_OPUS);
    /// Зашифрованный сжатый Opus.
    pub const OPUS_ENCRYPTED: Self = Self::encrypted(DataType::AUDIO_OPUS);
    /// Незашифрованный поток метрик.
    pub const METRICS: Self = Self::plain(DataType::METRICS);
    /// Незашифрованный поток команд.
    pub const COMMAND: Self = Self::plain(DataType::COMMAND);
}

/// Один предкомпилированный шаг выполнения узла в [`ExecPlan`].
#[derive(Debug, Clone)]
pub struct ExecStep {
    pub node_id: NodeId,
    /// Индексы входных слотов в арене `AudioRunner::topic_slots`.
    pub inputs: Box<[usize]>,
    /// Индекс выходного слота в арене (или `None` для sink-узлов).
    pub output: Option<usize>,
    /// Предрасчитанный `Identity` для `AudioProcessCtx::out_identity`.
    pub out_identity: Identity,
}

/// Плоский скомпилированный план выполнения графа без `HashMap` на RT-тике.
#[derive(Debug, Clone, Default)]
pub struct ExecPlan {
    pub steps: Box<[ExecStep]>,
    pub num_slots: usize,
    /// Быстрое отображение внешних топиков в слоты арены (для раскладки `external_inputs`).
    pub external_slots: Box<[(TopicId, usize)]>,
    /// Отображение `TopicId -> slot` (только для `AudioRunner::frame()` и отладки).
    pub topic_to_slot: FxHashMap<TopicId, usize>,
}

impl ExecPlan {
    pub fn compile(route: &RouteTable) -> Self {
        let mut topic_to_slot: FxHashMap<TopicId, usize> =
            FxHashMap::with_capacity_and_hasher(route.topics.len(), Default::default());
        let mut next_slot = 0usize;

        let mut get_or_alloc = |topic: TopicId| -> usize {
            if let Some(&slot) = topic_to_slot.get(&topic) {
                slot
            } else {
                let slot = next_slot;
                next_slot += 1;
                topic_to_slot.insert(topic, slot);
                slot
            }
        };

        // Внешние источники: топики, у которых нет узла-владельца с телом в `exec_order`,
        // но на них могут ссылаться подписчики (или они зарегистрированы как external).
        let mut external_slots = Vec::new();
        for &topic in route.topics.keys() {
            let slot = get_or_alloc(topic);
            external_slots.push((topic, slot));
        }

        let mut steps = Vec::with_capacity(route.exec_order.len());
        for &node_id in &route.exec_order {
            let inputs: Box<[usize]> = route
                .subs_of
                .get(&node_id)
                .map(|in_topics| in_topics.iter().map(|&tp| get_or_alloc(tp)).collect())
                .unwrap_or_default();

            let output = route.topic_of.get(&node_id).map(|&tp| get_or_alloc(tp));
            let out_identity = route.identity_of.get(&node_id).copied().unwrap_or_default();

            steps.push(ExecStep {
                node_id,
                inputs,
                output,
                out_identity,
            });
        }

        Self {
            steps: steps.into_boxed_slice(),
            num_slots: next_slot,
            external_slots: external_slots.into_boxed_slice(),
            topic_to_slot,
        }
    }

    #[inline]
    pub fn slot_of(&self, topic: TopicId) -> Option<usize> {
        self.topic_to_slot.get(&topic).copied()
    }
}

/// Чисто `Clone` таблица маршрутизации (без `Box<dyn Node>`),
/// пригодная для copy-on-write подмены через `watch<Arc<RouteTable>>`.
#[derive(Debug, Clone, Default)]
pub struct RouteTable {
    /// Топик -> список всех подписок на него.
    pub topics: FxHashMap<TopicId, Vec<Subscription>>,
    /// Узел -> его выходной топик (если `output.is_some()`).
    pub topic_of: FxHashMap<NodeId, TopicId>,
    /// Узел -> список топиков, на которые он подписан.
    pub subs_of: FxHashMap<NodeId, Vec<TopicId>>,
    /// Тип выходного порта для каждого топика.
    pub topic_port: FxHashMap<TopicId, PortSpec>,
    /// Допустимые типы входных портов для каждого узла.
    pub node_inputs: FxHashMap<NodeId, Vec<PortSpec>>,
    /// Идентификатор выхода узла: проставляется в `PcmFrame::identity` и `ProcessCtx::out_identity`.
    /// Если не задан — `Identity::default()`.
    pub identity_of: FxHashMap<NodeId, Identity>,
    /// Предрасчитанный топологический порядок выполнения узлов (обновляется при [`Self::validate`]).
    pub exec_order: Vec<NodeId>,
    /// Предкомпилированный плоский план выполнения (обновляется при [`Self::validate`]).
    pub exec_plan: ExecPlan,
}

impl RouteTable {
    /// Создаёт пустую таблицу маршрутизации.
    pub fn new() -> Self {
        Self::default()
    }

    /// Регистрирует узел и (опционально) его выходной топик без метаданных портов.
    pub fn register_node(&mut self, node: NodeId, out_topic: Option<TopicId>) {
        if let Some(topic) = out_topic {
            self.topic_of.insert(node, topic);
            self.topics.entry(topic).or_default();
        }
        self.subs_of.entry(node).or_default();
    }

    /// Регистрирует узел вместе с типами входных и выходного портов.
    pub fn register_node_with_ports(
        &mut self,
        node: NodeId,
        out_topic: Option<TopicId>,
        out_port: Option<PortSpec>,
        inputs: &[PortSpec],
    ) {
        self.register_node(node, out_topic);
        if let (Some(topic), Some(port)) = (out_topic, out_port) {
            self.topic_port.insert(topic, port);
        }
        self.node_inputs.insert(node, inputs.to_vec());
    }

    /// Добавляет подписку узла на топик (дубликаты игнорируются).
    /// Задаёт идентификатор выходных кадров узла.
    pub fn set_identity(&mut self, node: NodeId, identity: Identity) {
        self.identity_of.insert(node, identity);
    }

    pub fn add_subscription(&mut self, sub: Subscription) {
        let Some(topic) = sub.resolved_topic() else {
            return;
        };
        let list = self.topics.entry(topic).or_default();
        if !list
            .iter()
            .any(|existing| existing.subscriber == sub.subscriber)
        {
            list.push(sub);
        }
        let subs = self.subs_of.entry(sub.subscriber).or_default();
        if !subs.contains(&topic) {
            subs.push(topic);
        }
    }

    /// Удаляет подписку узла `subscriber` на топик `topic`.
    /// Возвращает `true`, если подписка существовала.
    pub fn remove_subscription(&mut self, subscriber: NodeId, topic: TopicId) -> bool {
        let mut removed = false;
        if let Some(list) = self.topics.get_mut(&topic) {
            let before = list.len();
            list.retain(|s| s.subscriber != subscriber);
            removed |= list.len() != before;
        }
        if let Some(subs) = self.subs_of.get_mut(&subscriber) {
            let before = subs.len();
            subs.retain(|&t| t != topic);
            removed |= subs.len() != before;
        }
        removed
    }

    /// Удаляет узел, его выходной топик, метаданные портов и все связанные подписки.
    pub fn remove_node(&mut self, node: NodeId) {
        if let Some(out_topic) = self.topic_of.remove(&node) {
            self.topics.remove(&out_topic);
            self.topic_port.remove(&out_topic);
        }
        self.node_inputs.remove(&node);
        self.identity_of.remove(&node);
        if let Some(in_topics) = self.subs_of.remove(&node) {
            for topic in in_topics {
                if let Some(subs) = self.topics.get_mut(&topic) {
                    subs.retain(|s| s.subscriber != node);
                }
            }
        }
    }

    /// Удаляет мёртвые подписки и метаданные для несуществующих узлов и топиков.
    pub fn normalize(&mut self) {
        let live_topics: FxHashSet<TopicId> = self.topic_of.values().copied().collect();
        let live_nodes: FxHashSet<NodeId> = self.subs_of.keys().copied().collect();

        self.topics.retain(|topic, subs| {
            if !live_topics.contains(topic) {
                return false;
            }
            subs.retain(|s| live_nodes.contains(&s.subscriber));
            true
        });

        self.topic_port
            .retain(|topic, _| live_topics.contains(topic));
        self.node_inputs.retain(|node, _| live_nodes.contains(node));
        self.identity_of.retain(|node, _| live_nodes.contains(node));

        for subs in self.subs_of.values_mut() {
            subs.retain(|topic| live_topics.contains(topic));
        }
    }

    /// Проверяет совместимость одного ребра `topic -> subscriber`.
    fn validate_edge(
        subscriber: NodeId,
        topic: TopicId,
        actual: PortSpec,
        expected_list: &[PortSpec],
    ) -> Option<SchemaError> {
        if expected_list.is_empty() {
            return Some(SchemaError::UnexpectedInput {
                subscriber,
                topic,
                actual,
            });
        }

        if expected_list.iter().any(|&exp| exp == actual) {
            return None;
        }

        if let Some(&same_type) = expected_list.iter().find(|exp| exp.ty == actual.ty) {
            return Some(SchemaError::FlagsMismatch {
                subscriber,
                topic,
                expected: same_type.flags,
                actual: actual.flags,
            });
        }

        Some(SchemaError::IncompatiblePort {
            subscriber,
            topic,
            expected: expected_list[0],
            actual,
        })
    }

    /// Выполняет полную валидацию схемы и пересчитывает [`Self::exec_order`].
    ///
    /// Не прерывается на первой ошибке — возвращает все найденные проблемы сразу.
    pub fn validate(&mut self) -> Result<(), SchemaErrors> {
        let mut errors = SchemaErrors::new();

        match self.compute_topo_order() {
            Some(order) => self.exec_order = order,
            None => errors.push(SchemaError::CycleDetected),
        }

        for (&subscriber, topics) in &self.subs_of {
            let expected_list = self.node_inputs.get(&subscriber);

            for &topic in topics {
                if !self.topics.contains_key(&topic) {
                    errors.push(SchemaError::MissingTopic { subscriber, topic });
                    continue;
                }

                let (Some(&actual), Some(expected)) = (self.topic_port.get(&topic), expected_list)
                else {
                    continue;
                };

                if let Some(err) = Self::validate_edge(subscriber, topic, actual, expected) {
                    errors.push(err);
                }
            }
        }

        if errors.is_empty() {
            self.exec_plan = ExecPlan::compile(self);
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Возвращает стабильный индекс топика в отсортированном по `TopicId` списке.
    pub fn path_to_topic(&self, target: TopicId) -> Option<usize> {
        let mut keys: Vec<_> = self.topics.keys().copied().collect();
        keys.sort_by_key(|t| t.0.as_u128());
        keys.iter().position(|t| *t == target)
    }

    /// Возвращает `true`, если в графе нет циклов.
    pub fn is_acyclic(&self) -> bool {
        self.compute_topo_order().is_some()
    }

    /// Вычисляет топологический порядок узлов (производители раньше потребителей).
    fn compute_topo_order(&self) -> Option<Vec<NodeId>> {
        let owner_of: FxHashMap<TopicId, NodeId> = self
            .topic_of
            .iter()
            .map(|(&node, &topic)| (topic, node))
            .collect();

        let mut state: FxHashMap<NodeId, u8> =
            FxHashMap::with_capacity_and_hasher(self.subs_of.len(), Default::default());
        let mut order = Vec::with_capacity(self.subs_of.len());

        fn dfs(
            node: NodeId,
            subs_of: &FxHashMap<NodeId, Vec<TopicId>>,
            owner_of: &FxHashMap<TopicId, NodeId>,
            state: &mut FxHashMap<NodeId, u8>,
            order: &mut Vec<NodeId>,
        ) -> bool {
            match state.get(&node).copied().unwrap_or(0) {
                1 => return false,
                2 => return true,
                _ => {}
            }
            state.insert(node, 1);

            if let Some(topics) = subs_of.get(&node) {
                for topic in topics {
                    if let Some(&producer) = owner_of.get(topic) {
                        if !dfs(producer, subs_of, owner_of, state, order) {
                            return false;
                        }
                    }
                }
            }

            state.insert(node, 2);
            order.push(node);
            true
        }

        for &node in self.subs_of.keys() {
            if state.get(&node).copied().unwrap_or(0) == 0
                && !dfs(node, &self.subs_of, &owner_of, &mut state, &mut order)
            {
                return None;
            }
        }

        Some(order)
    }
}

#[cfg(test)]
mod tests {
    use lib_utils::test::target_test;

    use super::*;
    use crate::engine::bus::Subscription;

    #[target_test]
    fn normalize_removes_dead_topics_and_subscriptions() {
        let mut rt = RouteTable::new();
        let n1 = NodeId::from_u128(1);
        let n2 = NodeId::from_u128(2);
        let t1 = TopicId::from_u128(10);
        let dead_topic = TopicId::from_u128(99);

        rt.register_node(n1, Some(t1));
        rt.register_node(n2, None);
        rt.add_subscription(Subscription::audio(n2, t1));
        rt.add_subscription(Subscription::audio(n2, dead_topic));

        rt.normalize();

        assert!(rt.topics.contains_key(&t1));
        assert!(!rt.topics.contains_key(&dead_topic));
        assert_eq!(rt.subs_of[&n2], vec![t1]);
    }

    #[target_test]
    fn is_acyclic_detects_direct_and_indirect_cycles() {
        let mut rt = RouteTable::new();
        let a = NodeId::from_u128(1);
        let b = NodeId::from_u128(2);
        let ta = TopicId::from_u128(10);
        let tb = TopicId::from_u128(20);

        rt.register_node(a, Some(ta));
        rt.register_node(b, Some(tb));
        rt.add_subscription(Subscription::audio(b, ta));
        assert!(rt.is_acyclic());

        rt.add_subscription(Subscription::audio(a, tb));
        assert!(!rt.is_acyclic());
    }

    #[target_test]
    fn remove_node_cleans_outgoing_and_incoming_edges() {
        let mut rt = RouteTable::new();
        let a = NodeId::from_u128(1);
        let b = NodeId::from_u128(2);
        let ta = TopicId::from_u128(10);

        rt.register_node(a, Some(ta));
        rt.register_node(b, None);
        rt.add_subscription(Subscription::audio(b, ta));

        rt.remove_node(a);
        rt.normalize();

        assert!(!rt.topic_of.contains_key(&a));
        assert!(!rt.topics.contains_key(&ta));
        assert!(rt.subs_of[&b].is_empty());
    }

    #[target_test]
    fn validate_detects_encryption_media_and_unexpected_input() {
        let mut rt = RouteTable::new();
        let net_in = NodeId::from_u128(1);
        let opus_dec = NodeId::from_u128(2);
        let mix = NodeId::from_u128(3);
        let t_enc = TopicId::from_u128(10);

        rt.register_node_with_ports(net_in, Some(t_enc), Some(PortSpec::OPUS_ENCRYPTED), &[]);
        rt.register_node_with_ports(opus_dec, None, None, &[PortSpec::OPUS_PLAIN]);
        rt.register_node_with_ports(mix, None, None, &[PortSpec::PCM_PLAIN]);

        rt.add_subscription(Subscription::audio(opus_dec, t_enc));
        rt.add_subscription(Subscription::audio(mix, t_enc));
        rt.add_subscription(Subscription::audio(net_in, t_enc));

        let errs = rt.validate().expect_err("schema must fail validation");
        assert!(errs.contains(&SchemaError::FlagsMismatch {
            subscriber: opus_dec,
            topic: t_enc,
            expected: PortFlags::NONE,
            actual: PortFlags::ENCRYPTED,
        }));
        assert!(errs.contains(&SchemaError::IncompatiblePort {
            subscriber: mix,
            topic: t_enc,
            expected: PortSpec::PCM_PLAIN,
            actual: PortSpec::OPUS_ENCRYPTED,
        }));
        assert!(errs.contains(&SchemaError::UnexpectedInput {
            subscriber: net_in,
            topic: t_enc,
            actual: PortSpec::OPUS_ENCRYPTED,
        }));
    }
}
