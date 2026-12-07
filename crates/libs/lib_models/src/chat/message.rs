use lib_protocol::types::Utf8Bytes;
use lib_protocol::identifiers::{ChannelId, ChatId, GuildId, MessageId, UserId};
use serde::{Deserialize, Serialize};

/// Routing identity shared by messages, commands, and events.
#[derive(lib_codec::MessagePack)]
#[messagepack(enum_repr = EnumRepr::NameMap)]
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ChatTarget {
    Channel(ChannelId),
    Chat(ChatId),
    Guild(GuildId),
}

impl ChatTarget {
    pub const fn channel_id(&self) -> Option<ChannelId> {
        match self {
            Self::Channel(id) => Some(*id),
            _ => None,
        }
    }

    pub const fn chat_id(&self) -> Option<ChatId> {
        match self {
            Self::Chat(id) => Some(*id),
            _ => None,
        }
    }

    pub const fn guild_id(&self) -> Option<GuildId> {
        match self {
            Self::Guild(id) => Some(*id),
            _ => None,
        }
    }
}

#[derive(lib_codec::MessagePack)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: MessageId,
    pub target: ChatTarget,
    pub user_id: UserId,
    pub content: Utf8Bytes,
    pub created_at: i64,
    pub edited_at: Option<i64>,
    pub reply_to: Option<MessageId>,
}
