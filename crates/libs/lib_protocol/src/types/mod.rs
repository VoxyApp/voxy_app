//! Общие типы данных

use super::identifiers::{ChannelId, GuildId, UserId};
#[cfg(feature = "envelope")]
#[cfg(feature = "codec")]
use bytes::Bytes;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub use command_type::CommandType;
pub use event_type::EventType;
pub use flags::Flags;
pub use identity::{Identity, Slot, Ssrc};
pub use lang::Lang;
pub use region::Region;
pub use resume::{ResumeHash, ResumeSecret};
pub use source_kind::SourceKind;
pub use trust_level::TrustLevel;
pub use utf8::Utf8Bytes;
pub use stream::{Kind, OpenedStream, StreamKind, WantedStream, KIND_SIZE};

pub mod uuid {
    pub use uuid::*;
}

mod command_type;
mod event_type;
mod flags;
mod identity;
mod lang;
mod region;
mod resume;
mod source_kind;
mod trust_level;
mod utf8;
pub mod stream;

#[derive(Debug, Clone)]
#[cfg(feature = "envelope")]
pub struct Message<T> {
    pub envelope: crate::envelope::Envelope<T>,
    pub data: Bytes,
}

#[cfg(feature = "envelope")]
impl<T: crate::envelope::EnvelopePayload> Message<T> {
    #[cfg(feature = "codec")]
    pub fn from_bytes(data: Bytes) -> crate::Result<Self> {
        let envelope = crate::decode(&data)?;
        Ok(Self { envelope, data })
    }
}

#[cfg(feature = "envelope")]
impl<T> Message<T> {
    pub fn as_bytes(&self) -> &Bytes {
        &self.data
    }

    pub fn into_bytes(self) -> Bytes {
        self.data
    }
}

#[cfg(feature = "envelope")]
impl Message<Bytes> {
    pub fn from_raw_bytes(data: Bytes) -> crate::Result<Self> {
        let envelope = crate::envelope::Envelope::from_raw_bytes(&data)?;
        Ok(Self { envelope, data })
    }
}

#[derive(lib_codec::MessagePack)]
#[messagepack(enum_repr = EnumRepr::NameMap)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum UserStatus {
    Online = 0,
    Idle = 1,
    DND = 2,
    Offline = 3,
}

#[derive(lib_codec::MessagePack)]
#[messagepack(enum_repr = EnumRepr::NameMap)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum ChannelType {
    Text = 0,
    Voice = 1,
    Video = 2,
    Collab = 3,
}

#[derive(lib_codec::MessagePack)]
#[messagepack(enum_repr = EnumRepr::NameMap)]
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default)]
#[repr(u8)]
#[non_exhaustive]
pub enum HeartbeatKind {
    #[default]
    Ping = 0,
    Pong = 1,
    Stats(HeartbeatStats) = 2,
}

#[derive(lib_codec::MessagePack)]
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct HeartbeatStats {
    pub stats: ConnectionStats,
    #[serde(default)]
    #[messagepack(default)]
    pub sequence: u64,
}

#[derive(lib_codec::MessagePack)]
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ConnectionStats {
    pub rtt: u32,

    #[serde(default)]
    #[messagepack(default)]
    pub packets_sent: u32,

    #[serde(default)]
    #[messagepack(default)]
    pub packets_lost: u32,

    #[serde(default)]
    #[messagepack(default)]
    pub bytes_sent: u64,

    #[serde(default)]
    #[messagepack(default)]
    pub bytes_received: u64,
}

#[derive(lib_codec::MessagePack)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: UserId,
    pub name: String,
    pub status: UserStatus,
    pub avatar: Option<String>,
}

#[derive(lib_codec::MessagePack)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Channel {
    pub id: ChannelId,
    pub guild_id: GuildId,
    pub name: String,
    pub channel_type: ChannelType,
    pub position: i32,
}

#[derive(lib_codec::MessagePack)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Guild {
    pub id: GuildId,
    pub name: String,
    pub owner_id: UserId,
    pub icon: Option<String>,
}

#[derive(lib_codec::MessagePack)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Member {
    pub user_id: UserId,
    pub guild_id: GuildId,
    pub roles: Vec<String>,
    #[messagepack(with = crate::codec_adapters::Rfc3339Utc)]
    pub joined_at: chrono::DateTime<chrono::Utc>,
}
