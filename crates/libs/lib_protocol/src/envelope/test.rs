use bytes::Bytes;
use serde::{Deserialize, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};

use crate::{
    envelope::{EnvelopePayload, ServiceKind, ServiceTypeTrait},
    identifiers::{ChannelId, ChatId, GuildId, MessageId, UserId},
};

pub struct Chat;
impl ServiceTypeTrait for Chat {
    const SERVICE: ServiceKind = ServiceKind::new(1);
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ChatType {
    Direct,
    Group,
    Guild(GuildId),
}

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
}

#[derive(Debug, Clone, Copy, Serialize_repr, Deserialize_repr, PartialEq, Eq)]
#[repr(u8)]
pub enum ChatCommandType {
    Echo = 0,
    Send = 4,
}

impl ChatCommandType {
    #[inline]
    pub const fn into_kind(self) -> super::EnvelopeKind {
        super::EnvelopeKind::from_command(self as u8)
    }
}

#[derive(Debug, Clone)]
pub enum ChatCommand {
    Echo {
        content: Bytes,
    },
    Send {
        target: ChatTarget,
        content: Bytes,
        reply_to: Option<MessageId>,
        nonce: u64,
    },
}

impl ChatCommand {
    pub const fn kind(&self) -> ChatCommandType {
        match self {
            Self::Echo { .. } => ChatCommandType::Echo,
            Self::Send { .. } => ChatCommandType::Send,
        }
    }

    pub const fn channel_id(&self) -> Option<ChannelId> {
        match self {
            Self::Send { target, .. } => target.channel_id(),
            Self::Echo { .. } => None,
        }
    }
}

impl serde::Serialize for ChatCommand {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeTuple;
        match self {
            Self::Echo { content } => {
                let mut t = s.serialize_tuple(1)?;
                t.serialize_element(content)?;
                t.end()
            }
            Self::Send {
                target,
                content,
                reply_to,
                nonce,
            } => {
                let mut t = s.serialize_tuple(4)?;
                t.serialize_element(target)?;
                t.serialize_element(content)?;
                t.serialize_element(reply_to)?;
                t.serialize_element(nonce)?;
                t.end()
            }
        }
    }
}

impl EnvelopePayload for ChatCommand {
    type Service = Chat;

    #[inline]
    fn envelope_kind(&self) -> super::EnvelopeKind {
        self.kind().into_kind()
    }

    fn deserialize_body<'de, D: serde::Deserializer<'de>>(
        kind: super::EnvelopeKind,
        d: D,
    ) -> Result<Self, D::Error> {
        use serde::de::{Error, SeqAccess, Visitor};
        use std::fmt;

        let code = kind
            .command_byte()
            .ok_or_else(|| D::Error::custom("expected command kind"))?;

        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = ChatCommand;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("ChatCommand body")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, _seq: A) -> Result<Self::Value, A::Error> {
                Err(A::Error::custom("unreachable"))
            }
        }
        // Простейший путь: match по code, каждое тело — tuple из полей
        match code {
            x if x == ChatCommandType::Echo as u8 => {
                struct EchoV;
                impl<'de> Visitor<'de> for EchoV {
                    type Value = ChatCommand;
                    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                        f.write_str("Echo body")
                    }
                    fn visit_seq<A: SeqAccess<'de>>(
                        self,
                        mut seq: A,
                    ) -> Result<Self::Value, A::Error> {
                        let content: Bytes = seq
                            .next_element()?
                            .ok_or_else(|| A::Error::invalid_length(0, &self))?;
                        Ok(ChatCommand::Echo { content })
                    }
                }
                d.deserialize_tuple(1, EchoV)
            }
            x if x == ChatCommandType::Send as u8 => {
                struct SendV;
                impl<'de> Visitor<'de> for SendV {
                    type Value = ChatCommand;
                    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                        f.write_str("Send body")
                    }
                    fn visit_seq<A: SeqAccess<'de>>(
                        self,
                        mut seq: A,
                    ) -> Result<Self::Value, A::Error> {
                        let target: ChatTarget = seq
                            .next_element()?
                            .ok_or_else(|| A::Error::invalid_length(0, &self))?;
                        let content: Bytes = seq
                            .next_element()?
                            .ok_or_else(|| A::Error::invalid_length(1, &self))?;
                        let reply_to: Option<MessageId> = seq
                            .next_element()?
                            .ok_or_else(|| A::Error::invalid_length(2, &self))?;
                        let nonce: u64 = seq
                            .next_element()?
                            .ok_or_else(|| A::Error::invalid_length(3, &self))?;
                        Ok(ChatCommand::Send {
                            target,
                            content,
                            reply_to,
                            nonce,
                        })
                    }
                }
                d.deserialize_tuple(4, SendV)
            }
            _ => Err(D::Error::custom(format!(
                "unknown ChatCommand kind: {code}"
            ))),
        }
        .map(|r: ChatCommand| r)
        .or_else(|e| {
            let _ = V;
            Err(e)
        })
    }
}

#[derive(Debug, Clone, Copy, Serialize_repr, Deserialize_repr, PartialEq, Eq)]
#[repr(u8)]
pub enum ChatEventType {
    Typing = 3,
    Echo = 6,
}

impl ChatEventType {
    #[inline]
    pub const fn into_kind(self) -> super::EnvelopeKind {
        super::EnvelopeKind::from_event(self as u8)
    }
}

#[derive(Debug, Clone)]
pub enum ChatEvent {
    Typing { target: ChatTarget, user_id: UserId },
}

impl ChatEvent {
    pub const fn kind(&self) -> ChatEventType {
        match self {
            Self::Typing { .. } => ChatEventType::Typing,
        }
    }
}

impl serde::Serialize for ChatEvent {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeTuple;
        match self {
            Self::Typing { target, user_id } => {
                let mut t = s.serialize_tuple(2)?;
                t.serialize_element(target)?;
                t.serialize_element(user_id)?;
                t.end()
            }
        }
    }
}

impl EnvelopePayload for ChatEvent {
    type Service = Chat;

    #[inline]
    fn envelope_kind(&self) -> super::EnvelopeKind {
        self.kind().into_kind()
    }

    fn deserialize_body<'de, D: serde::Deserializer<'de>>(
        kind: super::EnvelopeKind,
        d: D,
    ) -> Result<Self, D::Error> {
        use serde::de::{Error, SeqAccess, Visitor};
        use std::fmt;

        let code = kind
            .event_byte()
            .ok_or_else(|| D::Error::custom("expected event kind"))?;

        match code {
            x if x == ChatEventType::Typing as u8 => {
                struct TypingV;
                impl<'de> Visitor<'de> for TypingV {
                    type Value = ChatEvent;
                    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                        f.write_str("Typing body")
                    }
                    fn visit_seq<A: SeqAccess<'de>>(
                        self,
                        mut seq: A,
                    ) -> Result<Self::Value, A::Error> {
                        let target: ChatTarget = seq
                            .next_element()?
                            .ok_or_else(|| A::Error::invalid_length(0, &self))?;
                        let user_id: UserId = seq
                            .next_element()?
                            .ok_or_else(|| A::Error::invalid_length(1, &self))?;
                        Ok(ChatEvent::Typing { target, user_id })
                    }
                }
                d.deserialize_tuple(2, TypingV)
            }
            _ => Err(D::Error::custom(format!("unknown ChatEvent kind: {code}"))),
        }
    }
}
