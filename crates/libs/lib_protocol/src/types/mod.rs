//! Общие типы данных

use super::identifiers::{ChannelId, GuildId, UserId};
use bytes::Bytes;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_repr::{Deserialize_repr, Serialize_repr};

pub use blake3_hash::Blake3Hash;
pub use command_type::CommandType;
pub use event_type::EventType;
pub use flags::Flags;
pub use lang::Lang;
pub use region::Region;
pub use service_type::ServiceType;
pub use sha256_hash::Sha256Hash;
pub use stream_type::{MaskSize, StreamType, StreamTypeMask};
pub use trust_level::TrustLevel;

pub mod uuid {
    pub use uuid::*;
}

mod bench;
mod blake3_hash;
mod command_type;
mod event_type;
mod flags;
mod lang;
mod region;
mod service_type;
mod sha256_hash;
mod stream_type;
mod trust_level;

/// Трейт для добавления метода случайной генерации
pub trait Random {
    fn rand() -> Self;
}

#[derive(Debug, Clone)]
#[cfg(feature = "envelope")]
pub struct Message<T: DeserializeOwned> {
    pub envelope: crate::envelope::Envelope<T>,
    pub data: Bytes,
}

#[cfg(feature = "envelope")]
impl Message<Bytes> {
    /// Создает сообщение из байтов с payload = Bytes
    pub fn from_raw_bytes(data: Bytes) -> crate::Result<Self> {
        let envelope = crate::envelope::Envelope::from_raw_bytes(&data)?;
        Ok(Self { envelope, data })
    }
}

#[cfg(feature = "envelope")]
impl<T: DeserializeOwned> Message<T> {
    /// Создает сообщение из байтов, сохраняя их
    #[cfg(feature = "codec")]
    pub fn from_bytes(data: Bytes) -> crate::Result<Self> {
        let envelope = crate::decode(&data)?;

        Ok(Self { envelope, data })
    }

    /// Получить ссылку на raw байты
    pub fn as_bytes(&self) -> &Bytes {
        &self.data
    }

    /// Извлечь raw байты
    pub fn into_bytes(self) -> Bytes {
        self.data
    }
}

// Константы размеров сообщений
pub const CONTROL_MESSAGE_SIZE: usize = 4096;
pub const CHAT_MESSAGE_SIZE: usize = 8192;
pub const FILE_MESSAGE_SIZE: usize = 65536;
pub const NOTIFICATION_MESSAGE_SIZE: usize = 4096;
pub const PRESENCE_MESSAGE_SIZE: usize = 4096;
pub const VOICE_CONTROL_MESSAGE_SIZE: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum UserStatus {
    Online = 0,
    Idle = 1,
    DND = 2,
    Offline = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum ChannelType {
    Text = 0,
    Voice = 1,
    Video = 2,
    Collab = 3,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default)]
#[repr(u8)]
#[non_exhaustive]
pub enum HeartbeatKind {
    #[default]
    Ping = 0,
    Pong = 1,
    Stats(HeartbeatStats) = 2,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct HeartbeatStats {
    pub stats: ConnectionStats,
    #[serde(default)]
    pub sequence: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ConnectionStats {
    pub rtt: u32,

    #[serde(default)]
    pub packets_sent: u32,

    #[serde(default)]
    pub packets_lost: u32,

    #[serde(default)]
    pub bytes_sent: u64,

    #[serde(default)]
    pub bytes_received: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: UserId,
    pub name: String,
    pub status: UserStatus,
    pub avatar: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Channel {
    pub id: ChannelId,
    pub guild_id: GuildId,
    pub name: String,
    pub channel_type: ChannelType,
    pub position: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Guild {
    pub id: GuildId,
    pub name: String,
    pub owner_id: UserId,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Member {
    pub user_id: UserId,
    pub guild_id: GuildId,
    pub roles: Vec<String>,
    pub joined_at: chrono::DateTime<chrono::Utc>,
}
