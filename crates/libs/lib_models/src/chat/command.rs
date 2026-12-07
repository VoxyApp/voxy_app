//! Команды чата

use crate::chat::ChatService;
use bytes::Bytes;
use lib_protocol::identifiers::{ChannelId, ChatId, GuildId, MessageId, UserId};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::chat::ChatTarget;

#[derive(lib_codec::MessagePack)]
#[messagepack(enum_repr = EnumRepr::NameMap)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ChatType {
    Direct,
    Group,
    Guild(GuildId),
}

crate::define_service_command! {
    service: ChatService,

    #[derive(Debug, Clone)]
    pub enum ChatCommand => pub enum ChatCommandType {
        unknown_error: UnknownChatCommandType
        repr: u8;

        Echo       = 0  => "echo" : {
            content: Bytes
        },
        Create     = 1  => "create" : {
            name: String,
            chat_type: ChatType,
            members: Vec<UserId>
        },
        Join       = 2  => "join" : {
            target: ChatTarget,
            invite_code: Option<String>
        },
        Leave      = 3  => "leave" : {
            target: ChatTarget
        },
        Send       = 4  => "send" : {
            target: ChatTarget,
            content: Bytes,
            reply_to: Option<MessageId>,
            nonce: u64
        },
        Edit       = 5  => "edit" : {
            target: ChatTarget,
            message_id: MessageId,
            content: Bytes
        },
        Delete     = 6  => "delete" : {
            target: ChatTarget,
            message_id: MessageId
        },
        Chats      = 7  => "chats" : {
            ids: Option<HashSet<ChatId>>
        },
        GetHistory = 8  => "get_history" : {
            target: ChatTarget,
            limit: u32,
            before: Option<MessageId>
        },
        MarkRead   = 9  => "mark_read" : {
            target: ChatTarget,
            up_to: MessageId
        },
    }
}

impl ChatCommand {
    pub const fn chat_id(&self) -> Option<ChatId> {
        match self {
            Self::Chats { .. } | Self::Echo { .. } | Self::Create { .. } => None,
            Self::Join { target, .. }
            | Self::Leave { target }
            | Self::Send { target, .. }
            | Self::Edit { target, .. }
            | Self::Delete { target, .. }
            | Self::GetHistory { target, .. }
            | Self::MarkRead { target, .. } => target.chat_id(),
        }
    }

    pub const fn channel_id(&self) -> Option<ChannelId> {
        match self {
            Self::Chats { .. } | Self::Echo { .. } | Self::Create { .. } => None,
            Self::Join { target, .. }
            | Self::Leave { target }
            | Self::Send { target, .. }
            | Self::Edit { target, .. }
            | Self::Delete { target, .. }
            | Self::GetHistory { target, .. }
            | Self::MarkRead { target, .. } => target.channel_id(),
        }
    }

    pub const fn nonce(&self) -> Option<u64> {
        match self {
            Self::Send { nonce, .. } => Some(*nonce),
            _ => None,
        }
    }

    pub fn content(&self) -> &[u8] {
        match self {
            Self::Send { content, .. } | Self::Edit { content, .. } => content,
            _ => &[],
        }
    }
}
