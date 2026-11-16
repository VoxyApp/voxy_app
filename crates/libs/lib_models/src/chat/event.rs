//! События чата

use crate::chat::ChatService;
use bytes::Bytes;
use lib_protocol::identifiers::{ChannelId, ChatId, GuildId, MessageId, UserId};
use serde::{Deserialize, Serialize};

use crate::chat::ChatMessage;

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

crate::define_service_event! {
    service: ChatService,

    #[derive(Debug, Clone)]
    pub enum ChatEvent => pub enum ChatEventType {
        unknown_error: UnknownChatEventType
        repr: u8;

        MessageCreated  = 0  => "message_created"  : { message: ChatMessage },
        Edited          = 1  => "edited"           : { target: ChatTarget, message_id: MessageId, content: Bytes },
        Deleted         = 2  => "deleted"          : { target: ChatTarget, message_id: MessageId },
        Typing          = 3  => "typing"           : { target: ChatTarget, user_id: UserId },
        Pinned          = 4  => "pinned"           : { target: ChatTarget, message_id: MessageId },
        Unpinned        = 5  => "unpinned"         : { target: ChatTarget, message_id: MessageId },
        Echo            = 6  => "echo"             : { content: Bytes },
        Read            = 7  => "read"             : { target: ChatTarget, user_id: UserId, up_to: MessageId },
        Delivered       = 8  => "delivered"        : { message_id: MessageId, nonce: u64 },
        ReactionAdded   = 9  => "reaction_added"   : { target: ChatTarget, message_id: MessageId, user_id: UserId, emoji: String },
        ReactionRemoved = 10 => "reaction_removed" : { target: ChatTarget, message_id: MessageId, user_id: UserId, emoji: String },
        Created         = 11 => "created"          : { target: ChatTarget, chat_id: ChatId, name: String },
        History         = 12 => "history"          : { target: ChatTarget, messages: Vec<Bytes> },
        Joined          = 13 => "joined"           : { target: ChatTarget, user_id: UserId },
        Left            = 14 => "left"             : { target: ChatTarget, user_id: UserId },
        Muted           = 15 => "muted"            : { target: ChatTarget, user_id: UserId },
        Unmuted         = 16 => "unmuted"          : { target: ChatTarget, user_id: UserId },
    }
}
