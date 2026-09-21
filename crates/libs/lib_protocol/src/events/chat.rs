//! События чата

use bytes::Bytes;
use serde::{Deserialize, Serialize};

use crate::{
    identifiers::{ChannelId, ChatId, MessageId, UserId},
    EventType,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum ChatTarget {
    Chat(ChatId),       // Direct или Group
    Channel(ChannelId), // Guild канал
}
impl ChatTarget {
    pub const fn chat_id(&self) -> Option<ChatId> {
        match self {
            ChatTarget::Chat(chat_id) => Some(*chat_id),
            ChatTarget::Channel(channel_id) => None,
        }
    }

    pub const fn channel_id(&self) -> Option<ChannelId> {
        match self {
            ChatTarget::Channel(channel_id) => Some(*channel_id),
            ChatTarget::Chat(chat_id) => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: MessageId,
    pub target: ChatTarget, // ← вместо channel_id
    pub user_id: UserId,
    pub content: Bytes,
    pub created_at: i64,
    pub edited_at: Option<i64>,
    pub reply_to: Option<MessageId>,
}

impl ChatMessage {
    pub const fn chat_id(&self) -> Option<ChatId> {
        self.target.chat_id()
    }

    pub const fn channel_id(&self) -> Option<ChannelId> {
        self.target.channel_id()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ChatEvent {
    Echo {
        content: Bytes,
    },

    Chats {
        chats: Vec<ChatId>,
    },

    Delivered {
        nonce: u64,
        message_id: MessageId,
    },

    ChatCreated {
        target: ChatTarget,
        name: String,
    },

    /// Новое сообщение
    MessageCreated(ChatMessage),

    /// Сообщение отредактировано
    MessageEdited(ChatMessage),

    /// Сообщение удалено
    MessageDeleted {
        target: ChatTarget,
        message_id: MessageId,
    },

    /// Пользователь печатает
    Typing {
        target: ChatTarget,
        user_id: UserId,
    },

    /// Пользователь зашел в чат/канал
    Joined {
        target: ChatTarget,
        user_id: UserId,
    },

    /// Пользователь вышел
    Left {
        target: ChatTarget,
        user_id: UserId,
    },

    /// Сообщения прочитаны
    Read {
        target: ChatTarget,
        user_id: UserId,
        up_to: MessageId,
    },

    History {
        target: ChatTarget,
        messages: Vec<ChatMessage>,
        has_more: bool,
    },

    Problem {
        target: ChatTarget,
        code: u16,
        message: String,
    },
}

impl ChatEvent {
    pub const fn target(&self) -> Option<&ChatTarget> {
        match self {
            ChatEvent::Echo { .. } => None,
            ChatEvent::Delivered { .. } => None,
            ChatEvent::MessageCreated(msg) => Some(&msg.target),
            ChatEvent::MessageEdited(msg) => Some(&msg.target),
            ChatEvent::MessageDeleted { target, .. } => Some(target),
            ChatEvent::Typing { target, .. } => Some(target),
            ChatEvent::Joined { target, .. } => Some(target),
            ChatEvent::Left { target, .. } => Some(target),
            ChatEvent::Read { target, .. } => Some(target),
            ChatEvent::History { target, .. } => Some(target),
            ChatEvent::Problem { target, .. } => Some(target),
            ChatEvent::Chats { .. } => None,
            ChatEvent::ChatCreated { target, .. } => Some(target),
        }
    }

    pub const fn chat_id(&self) -> Option<ChatId> {
        match self.target() {
            Some(target) => target.chat_id(),
            None => None,
        }
    }

    pub const fn channel_id(&self) -> Option<ChannelId> {
        match self.target() {
            Some(target) => target.channel_id(),
            None => None,
        }
    }

    pub const fn typ(&self) -> crate::EventType {
        match self {
            ChatEvent::Echo { .. } => EventType::Echo,
            ChatEvent::Delivered { .. } => EventType::Delivered,
            ChatEvent::MessageCreated(..) => EventType::Created,
            ChatEvent::MessageEdited(..) => EventType::Edited,
            ChatEvent::MessageDeleted { .. } => EventType::Deleted,
            ChatEvent::Typing { .. } => EventType::Typing,
            ChatEvent::Joined { .. } => EventType::Joined,
            ChatEvent::Left { .. } => EventType::Left,
            ChatEvent::Read { .. } => EventType::Read,
            ChatEvent::History { .. } => EventType::History,
            ChatEvent::Problem { .. } => EventType::Problem,
            ChatEvent::Chats { .. } => EventType::Got,
            ChatEvent::ChatCreated { .. } => EventType::Created,
        }
    }
}
