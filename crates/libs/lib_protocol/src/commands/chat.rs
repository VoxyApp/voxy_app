//! Команды чата

use std::collections::HashSet;

use bytes::Bytes;
use serde::{Deserialize, Serialize};

use crate::{
    envelope::EnvelopeKind,
    events::chat::ChatTarget,
    identifiers::{ChannelId, ChatId, GuildId, MessageId, UserId},
    CommandType, ServiceType,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ChatType {
    Direct,
    Group,
    Guild(GuildId),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action")]
pub enum ChatCommand {
    Echo {
        content: Bytes,
    },

    Create {
        name: String,
        chat_type: ChatType,
        members: Vec<UserId>,
    },

    Join {
        target: ChatTarget,
        invite_code: Option<String>,
    },

    Leave {
        target: ChatTarget,
    },

    /// Отправить сообщение
    Send {
        target: ChatTarget,
        content: Bytes,
        reply_to: Option<MessageId>,
        nonce: u64,
    },

    /// Редактировать сообщение
    Edit {
        target: ChatTarget,
        message_id: MessageId,
        content: Bytes,
    },

    /// Удалить сообщение
    Delete {
        target: ChatTarget,
        message_id: MessageId,
    },

    Chats {
        /// Could be empty. If empty, then get all chats
        ids: Option<HashSet<ChatId>>,
    },

    /// Получить историю
    GetHistory {
        target: ChatTarget,
        limit: u32,
        before: Option<MessageId>,
    },

    /// Прочитано
    MarkRead {
        target: ChatTarget,
        up_to: MessageId,
    },
}

impl ChatCommand {
    pub const fn as_kind(&self) -> EnvelopeKind {
        let command_type = match self {
            ChatCommand::Chats { .. } => CommandType::Get,
            ChatCommand::Echo { .. } => CommandType::Echo,
            ChatCommand::Send { .. } => CommandType::Send,
            ChatCommand::Edit { .. } => CommandType::Edit,
            ChatCommand::Delete { .. } => CommandType::Delete,
            ChatCommand::GetHistory { .. } => CommandType::Read,
            ChatCommand::MarkRead { .. } => CommandType::MarkRead,
            ChatCommand::Create { .. } => CommandType::Create,
            ChatCommand::Join { .. } => CommandType::Join,
            ChatCommand::Leave { .. } => CommandType::Leave,
        };

        EnvelopeKind::Command(command_type)
    }

    pub const fn chat_id(&self) -> Option<ChatId> {
        match self {
            ChatCommand::Chats { .. } => None,
            ChatCommand::Echo { .. } => None,
            ChatCommand::Create { .. } => None,
            ChatCommand::Join { target, .. } => target.chat_id(),
            ChatCommand::Leave { target } => target.chat_id(),
            ChatCommand::Send { target, .. } => target.chat_id(),
            ChatCommand::Edit { target, .. } => target.chat_id(),
            ChatCommand::Delete { target, .. } => target.chat_id(),
            ChatCommand::GetHistory { target, .. } => target.chat_id(),
            ChatCommand::MarkRead { target, .. } => target.chat_id(),
        }
    }

    pub const fn channel_id(&self) -> Option<ChannelId> {
        match self {
            ChatCommand::Chats { .. } => None,
            ChatCommand::Echo { .. } => None,
            ChatCommand::Create { .. } => None,
            ChatCommand::Join { target, .. } => target.channel_id(),
            ChatCommand::Leave { target } => target.channel_id(),
            ChatCommand::Send { target, .. } => target.channel_id(),
            ChatCommand::Edit { target, .. } => target.channel_id(),
            ChatCommand::Delete { target, .. } => target.channel_id(),
            ChatCommand::GetHistory { target, .. } => target.channel_id(),
            ChatCommand::MarkRead { target, .. } => target.channel_id(),
        }
    }

    pub const fn service(&self) -> ServiceType {
        ServiceType::Chat
    }

    pub const fn nonce(&self) -> Option<u64> {
        match self {
            ChatCommand::Send { nonce, .. } => Some(*nonce),
            _ => None,
        }
    }

    pub fn content(&self) -> &[u8] {
        match self {
            ChatCommand::Send { content, .. } => content,
            ChatCommand::Edit { content, .. } => content,
            _ => &[],
        }
    }
}
