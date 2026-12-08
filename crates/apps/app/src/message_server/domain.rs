//! Portable message payload domain, independent of UI and SQLx.
use lib_protocol::identifiers::MessageId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ReactionKind {
    Like,
    Heart,
    Fire,
    Laugh,
    Rocket,
}

impl ReactionKind {
    pub const ALL: [Self; 5] = [
        Self::Like,
        Self::Heart,
        Self::Fire,
        Self::Laugh,
        Self::Rocket,
    ];
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum MessageAttachment {
    VoiceNote {
        duration_secs: u32,
        samples: Vec<f32>,
    },
    File {
        name: String,
        size_label: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatMessageItem {
    pub id: MessageId,
    pub author: String,
    pub is_own: bool,
    pub text: String,
    pub timestamp: String,
    pub attachment: Option<MessageAttachment>,
    pub reactions: Vec<(ReactionKind, u32, bool)>,
    /// Локальная ревизия содержимого: уникальна для каждой версии сообщения в этом процессе
    /// (выдаёт `MessageViewStore`), не хранится и не передаётся. Ключ кэшей раскладки текста.
    #[serde(skip)]
    pub rev: u32,
}
