use lib_crypto::random::{self, Random};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Идентификатор стрима в QUIC соединении
///
/// Обертка над `quinn_proto::StreamId` для типобезопасности и сериализации.
/// StreamId в QUIC - 62-битное число, упакованное в VarInt.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StreamId(pub u64);

impl StreamId {
    pub const MAX: u64 = (1 << 62) - 1;

    /// Создает новый StreamId из сырого значения
    pub fn new(raw: u64) -> Self {
        if raw > Self::MAX {
            panic!("Invalid value, should be an integer less than 2^62")
        }

        Self(raw)
    }

    /// Возвращает сырое значение StreamId
    pub const fn raw(&self) -> u64 {
        self.0
    }

    /// Возвращает индекс стрима (порядковый номер среди стримов одного типа)
    pub const fn index(&self) -> u64 {
        self.0 >> 2
    }
}

impl From<u64> for StreamId {
    fn from(value: u64) -> Self {
        StreamId::new(value)
    }
}

impl From<StreamId> for u64 {
    fn from(value: StreamId) -> Self {
        value.0
    }
}

impl Random for StreamId {
    #[inline(always)]
    fn rand() -> Self {
        Self(random::random())
    }
}

impl fmt::Display for StreamId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "stream {} (raw: {})", self.index(), self.0)
    }
}

impl FromStr for StreamId {
    type Err = std::num::ParseIntError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.parse::<u64>().map(StreamId::new)
    }
}

impl PartialEq<u64> for StreamId {
    fn eq(&self, other: &u64) -> bool {
        self.0 == *other
    }
}
