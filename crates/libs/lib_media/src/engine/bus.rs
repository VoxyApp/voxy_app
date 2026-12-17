use lib_bus::OverflowPolicy;
use lib_protocol::uuid;
use std::fmt;

/// Дефолтная ёмкость канала для аудио-топиков в `lib_bus`.
pub const AUDIO_CHANNEL_CAPACITY: usize = 4;

/// Дефолтная ёмкость канала для управляющих команд в `lib_bus`.
pub const CMD_CHANNEL_CAPACITY: usize = 32;

/// Политика переполнения по умолчанию для аудио-топиков.
pub const AUDIO_OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::DropNewest;

/// Политика переполнения по умолчанию для команд.
pub const CMD_OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Block;

/// Бинарный идентификатор топика (16 байт, Copy, без аллокаций).
/// Можно заменить на реэкспорт из `id_type!(TopicId, "tp_")`, если добавишь его туда.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct TopicId(pub uuid::Uuid);

impl TopicId {
    #[inline(always)]
    pub fn new_v4() -> Self {
        Self(uuid::Uuid::new_v4())
    }

    #[inline(always)]
    pub fn now_v7() -> Self {
        Self(uuid::Uuid::now_v7())
    }

    #[inline(always)]
    pub const fn nil() -> Self {
        Self(uuid::Uuid::nil())
    }

    #[inline(always)]
    pub const fn from_u128(value: u128) -> Self {
        Self(uuid::Uuid::from_u128(value))
    }

    #[inline(always)]
    pub fn as_bytes(&self) -> &[u8; 16] {
        self.0.as_bytes()
    }
}

impl fmt::Display for TopicId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "tp_{}", self.0)
    }
}

/// Бинарный идентификатор узла графа (16 байт, Copy, без аллокаций).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct NodeId(pub uuid::Uuid);

impl NodeId {
    #[inline(always)]
    pub fn new_v4() -> Self {
        Self(uuid::Uuid::new_v4())
    }

    #[inline(always)]
    pub fn now_v7() -> Self {
        Self(uuid::Uuid::now_v7())
    }

    #[inline(always)]
    pub const fn nil() -> Self {
        Self(uuid::Uuid::nil())
    }

    #[inline(always)]
    pub const fn from_u128(value: u128) -> Self {
        Self(uuid::Uuid::from_u128(value))
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "n_{}", self.0)
    }
}

/// Цель подписки: либо уже известный `TopicId`, либо отложенная ссылка
/// на топик, созданный `k`-й операцией внутри текущего пакета `GraphEditor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubscriptionTarget {
    Topic(TopicId),
    Created(usize),
}

/// Описание подписки на топик внутри `RouteTable`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Subscription {
    pub subscriber: NodeId,
    pub target: SubscriptionTarget,
    pub policy: OverflowPolicy,
    pub capacity: usize,
}

impl Subscription {
    /// Аудио-подписка с дефолтными параметрами (`cap = 4`, `DropNewest`).
    #[inline]
    pub const fn audio(subscriber: NodeId, topic: TopicId) -> Self {
        Self {
            subscriber,
            target: SubscriptionTarget::Topic(topic),
            policy: AUDIO_OVERFLOW_POLICY,
            capacity: AUDIO_CHANNEL_CAPACITY,
        }
    }

    /// Аудио-подписка с отложенным резолвом топика (`Created(k)`).
    #[inline]
    pub const fn audio_created(subscriber: NodeId, kth: usize) -> Self {
        Self {
            subscriber,
            target: SubscriptionTarget::Created(kth),
            policy: AUDIO_OVERFLOW_POLICY,
            capacity: AUDIO_CHANNEL_CAPACITY,
        }
    }

    /// Командная подписка с дефолтными параметрами (`cap = 32`, `Block`).
    #[inline]
    pub const fn command(subscriber: NodeId, topic: TopicId) -> Self {
        Self {
            subscriber,
            target: SubscriptionTarget::Topic(topic),
            policy: CMD_OVERFLOW_POLICY,
            capacity: CMD_CHANNEL_CAPACITY,
        }
    }

    /// Разрешает `SubscriptionTarget::Created(k)` в конкретный `TopicId`.
    /// Возвращает `None`, если индекс выходит за пределы `created`.
    #[inline]
    pub fn resolve(mut self, created: &[TopicId]) -> Option<Self> {
        if let SubscriptionTarget::Created(idx) = self.target {
            let topic = *created.get(idx)?;
            self.target = SubscriptionTarget::Topic(topic);
        }
        Some(self)
    }

    /// Возвращает `TopicId`, если подписка уже разрешена.
    #[inline]
    pub const fn resolved_topic(&self) -> Option<TopicId> {
        match self.target {
            SubscriptionTarget::Topic(id) => Some(id),
            SubscriptionTarget::Created(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_sizes_and_copy_semantics() {
        assert_eq!(std::mem::size_of::<TopicId>(), 16);
        assert_eq!(std::mem::size_of::<NodeId>(), 16);
    }

    #[test]
    fn audio_and_command_defaults_match_plan() {
        let sub = NodeId::from_u128(1);
        let topic = TopicId::from_u128(2);

        let audio = Subscription::audio(sub, topic);
        assert_eq!(audio.capacity, 4);
        assert_eq!(audio.policy, OverflowPolicy::DropNewest);
        assert_eq!(audio.resolved_topic(), Some(topic));

        let cmd = Subscription::command(sub, topic);
        assert_eq!(cmd.capacity, 32);
        assert_eq!(cmd.policy, OverflowPolicy::Block);
        assert_eq!(cmd.resolved_topic(), Some(topic));
    }

    #[test]
    fn resolve_created_target() {
        let sub = NodeId::from_u128(10);
        let created = [TopicId::from_u128(100), TopicId::from_u128(200)];

        let pending = Subscription::audio_created(sub, 1);
        assert_eq!(pending.resolved_topic(), None);

        let resolved = pending.resolve(&created).expect("index 1 must exist");
        assert_eq!(resolved.resolved_topic(), Some(created[1]));

        let out_of_bounds = Subscription::audio_created(sub, 5);
        assert!(out_of_bounds.resolve(&created).is_none());
    }
}
