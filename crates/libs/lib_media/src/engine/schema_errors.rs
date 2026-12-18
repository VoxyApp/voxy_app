use crate::engine::{NodeId, PortFlags, PortSpec, TopicId};

/// Ошибки валидации схемы графа. Собираются все за один проход [`RouteTable::validate`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SchemaError {
    /// В графе обнаружен цикл зависимостей.
    #[error("cycle detected in route graph")]
    CycleDetected,
    /// Узел подписан на топик, которого нет в таблице маршрутизации.
    #[error("subscriber {subscriber:?} subscribed to missing topic {topic:?}")]
    MissingTopic {
        /// Узел-подписчик.
        subscriber: NodeId,
        /// Несуществующий топик.
        topic: TopicId,
    },
    /// Узел-источник (`inputs: &[]`) подписан на входящий топик.
    #[error("source node {subscriber:?} has unexpected input topic {topic:?} with port {actual:?}")]
    UnexpectedInput {
        /// Узел-источник.
        subscriber: NodeId,
        /// Лишний входящий топик.
        topic: TopicId,
        /// Спецификация порта этого топика.
        actual: PortSpec,
    },
    /// Тип данных (`DataType`) на выходе источника несовместим со входами подписчика.
    #[error(
        "incompatible port for subscriber {subscriber:?} on topic {topic:?}: expected {expected:?}, got {actual:?}"
    )]
    IncompatiblePort {
        /// Узел-подписчик.
        subscriber: NodeId,
        /// Входящий топик.
        topic: TopicId,
        /// Ожидаемый тип порта (первый в списке входов подписчика).
        expected: PortSpec,
        /// Фактический тип порта топика.
        actual: PortSpec,
    },
    /// Тип данных совпадает, но не совпадают флаги порта (`PortFlags`).
    #[error(
        "port flags mismatch for subscriber {subscriber:?} on topic {topic:?}: expected {expected:?}, got {actual:?}"
    )]
    FlagsMismatch {
        /// Узел-подписчик.
        subscriber: NodeId,
        /// Входящий топик.
        topic: TopicId,
        /// Ожидаемые флаги порта.
        expected: PortFlags,
        /// Фактические флаги на топике.
        actual: PortFlags,
    },
    /// Очередь коммитов к RT-потоку переполнена: правка не применена, рабочая схема не тронута.
    #[error("rt commit queue is full: need {needed} slot(s), {free} free")]
    CommitQueueFull {
        /// Сколько слотов нужно для этой правки.
        needed: usize,
        /// Сколько свободно.
        free: usize,
    },
}

/// Набор ошибок валидации схемы графа, собранных за один проход [`RouteTable::validate`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid route schema ({} error(s)): {}", .0.len(), format_schema_errors(.0))]
pub struct SchemaErrors(pub Vec<SchemaError>);

impl SchemaErrors {
    /// Создаёт пустой набор ошибок.
    #[inline]
    pub fn new() -> Self {
        Self(Vec::new())
    }

    /// Создаёт набор ошибок из готового вектора.
    #[inline]
    pub fn from_vec(errors: Vec<SchemaError>) -> Self {
        Self(errors)
    }

    /// Проверяет, содержит ли набор указанную ошибку.
    #[inline]
    pub fn contains(&self, err: &SchemaError) -> bool {
        self.0.contains(err)
    }

    /// Количество ошибок в наборе.
    #[inline]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Возвращает `true`, если ошибок нет.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Срез всех ошибок.
    #[inline]
    pub fn as_slice(&self) -> &[SchemaError] {
        &self.0
    }

    /// Итератор по ошибкам.
    #[inline]
    pub fn iter(&self) -> std::slice::Iter<'_, SchemaError> {
        self.0.iter()
    }

    /// Добавляет ошибку валидации в набор.
    #[inline]
    pub fn push(&mut self, err: SchemaError) {
        self.0.push(err);
    }

    /// Извлекает внутренний `Vec<SchemaError>`.
    #[inline]
    pub fn into_inner(self) -> Vec<SchemaError> {
        self.0
    }
}

impl Default for SchemaErrors {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl From<Vec<SchemaError>> for SchemaErrors {
    #[inline]
    fn from(errors: Vec<SchemaError>) -> Self {
        Self(errors)
    }
}

impl AsRef<[SchemaError]> for SchemaErrors {
    #[inline]
    fn as_ref(&self) -> &[SchemaError] {
        &self.0
    }
}

impl<'a> IntoIterator for &'a SchemaErrors {
    type Item = &'a SchemaError;
    type IntoIter = std::slice::Iter<'a, SchemaError>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl IntoIterator for SchemaErrors {
    type Item = SchemaError;
    type IntoIter = std::vec::IntoIter<SchemaError>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

pub fn format_schema_errors(errors: &[SchemaError]) -> String {
    errors
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}
