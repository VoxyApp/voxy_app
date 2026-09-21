use std::fmt;

use crate::identifiers::StreamId;
use quinn::{Dir, Side, StreamId as QuinnStreamId, VarInt};

impl StreamId {
    /// Создает StreamId из компонентов
    pub fn from_parts(initiator: Side, dir: Dir, index: u64) -> Self {
        // Формула из quinn-proto: (index << 2) | ((dir as u64) << 1) | initiator as u64
        let value = (index << 2) | ((dir as u64) << 1) | (initiator as u64);
        Self(value)
    }

    /// Определяет, какая сторона инициировала стрим
    pub fn initiator(&self) -> Side {
        if self.0 & 0x1 == 0 {
            Side::Client
        } else {
            Side::Server
        }
    }

    /// Определяет направление стрима
    pub fn dir(&self) -> Dir {
        if self.0 & 0x2 == 0 {
            Dir::Bi
        } else {
            Dir::Uni
        }
    }

    /// Проверяет, является ли стрим клиентским (инициирован клиентом)
    pub fn is_client_initiated(&self) -> bool {
        self.initiator() == Side::Client
    }

    /// Проверяет, является ли стрим серверным (инициирован сервером)
    pub fn is_server_initiated(&self) -> bool {
        self.initiator() == Side::Server
    }

    /// Проверяет, является ли стрим двунаправленным
    pub fn is_bidirectional(&self) -> bool {
        self.dir() == Dir::Bi
    }

    /// Проверяет, является ли стрим однонаправленным
    pub fn is_unidirectional(&self) -> bool {
        self.dir() == Dir::Uni
    }

    /// Создает StreamId для клиентского двунаправленного стрима
    pub fn client_bi(index: u64) -> Self {
        Self::from_parts(Side::Client, Dir::Bi, index)
    }

    /// Создает StreamId для клиентского однонаправленного стрима
    pub fn client_uni(index: u64) -> Self {
        Self::from_parts(Side::Client, Dir::Uni, index)
    }

    /// Создает StreamId для серверного двунаправленного стрима
    pub fn server_bi(index: u64) -> Self {
        Self::from_parts(Side::Server, Dir::Bi, index)
    }

    /// Создает StreamId для серверного однонаправленного стрима
    pub fn server_uni(index: u64) -> Self {
        Self::from_parts(Side::Server, Dir::Uni, index)
    }
}

// Из QuinnStreamId в наш StreamId
impl From<QuinnStreamId> for StreamId {
    fn from(value: QuinnStreamId) -> Self {
        let int: VarInt = value.into();
        int.into()
    }
}

// Из нашего StreamId в QuinnStreamId
impl From<StreamId> for QuinnStreamId {
    fn from(value: StreamId) -> Self {
        let int: VarInt = value.into();
        QuinnStreamId::from(int)
    }
}

// Из VarInt в наш StreamId
impl From<VarInt> for StreamId {
    fn from(value: VarInt) -> Self {
        StreamId(value.into_inner())
    }
}

// Из нашего StreamId в VarInt
impl From<StreamId> for VarInt {
    fn from(value: StreamId) -> Self {
        VarInt::from_u64(value.0).expect("StreamId must fit in VarInt")
    }
}

impl fmt::Display for StreamId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let initiator = match self.initiator() {
            Side::Client => "client",
            Side::Server => "server",
        };
        let dir = match self.dir() {
            Dir::Uni => "uni",
            Dir::Bi => "bi",
        };
        write!(
            f,
            "{} {}directional stream {} (raw: {})",
            initiator,
            dir,
            self.index(),
            self.0
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_from_parts() {
        let id = StreamId::from_parts(Side::Client, Dir::Bi, 5);
        assert_eq!(id.raw(), 20); // 5 << 2 = 20
        assert!(id.is_client_initiated());
        assert!(id.is_bidirectional());
        assert_eq!(id.index(), 5);
    }

    #[test]
    fn test_quinn_conversion() {
        let our_id = StreamId::client_bi(42);

        // В QuinnStreamId
        let quinn_id: QuinnStreamId = our_id.into();
        let quinn_id_int: VarInt = quinn_id.into();
        assert_eq!(quinn_id_int, VarInt::from_u64(168u64).unwrap()); // 42 << 2 = 168

        // Обратно в наш StreamId
        let back: StreamId = quinn_id.into();
        assert_eq!(back, our_id);
    }

    #[test]
    fn test_varint_conversion() {
        let our_id = StreamId::client_bi(100);

        // В VarInt
        let var_int: VarInt = our_id.into();
        assert_eq!(var_int.into_inner(), 400); // 100 << 2 = 400

        // Обратно
        let back: StreamId = var_int.into();
        assert_eq!(back, our_id);
    }

    #[test]
    fn test_stream_id_creation() {
        // Клиентский двунаправленный
        let id = StreamId::client_bi(0);
        assert_eq!(id.raw(), 0);
        assert!(id.is_client_initiated());
        assert!(id.is_bidirectional());
        assert_eq!(id.index(), 0);

        let id = StreamId::client_bi(1);
        assert_eq!(id.raw(), 4); // 1 << 2 = 4
        assert_eq!(id.index(), 1);

        // Клиентский однонаправленный
        let id = StreamId::client_uni(0);
        assert_eq!(id.raw(), 2);
        assert!(id.is_client_initiated());
        assert!(id.is_unidirectional());

        // Серверный двунаправленный
        let id = StreamId::server_bi(0);
        assert_eq!(id.raw(), 1);
        assert!(id.is_server_initiated());
        assert!(id.is_bidirectional());

        // Серверный однонаправленный
        let id = StreamId::server_uni(0);
        assert_eq!(id.raw(), 3);
        assert!(id.is_server_initiated());
        assert!(id.is_unidirectional());
    }

    #[test]
    fn test_display() {
        let id = StreamId::client_bi(5);
        assert_eq!(id.to_string(), "client bidirectional stream 5 (raw: 20)");

        let id = StreamId::server_uni(3);
        assert_eq!(
            id.to_string(),
            "server unidirectional stream 3 (raw: 15)" // 3 << 2 | 0b11 = 12 + 3 = 15
        );
    }
}
