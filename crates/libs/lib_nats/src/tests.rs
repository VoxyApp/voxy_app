use bytes::Bytes;
use lib_protocol::envelope::{EnvelopeKind, EnvelopePayload, ServiceKind, ServiceTypeTrait};
use lib_protocol::identifiers::{ChannelId, UserId};

use crate::message::NatsMessageTopic;
use crate::service_topics;

pub struct ChatTopics;
service_topics!(ChatTopics, Chat, "chat");

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ChatTarget {
    Channel(ChannelId),
    Direct(UserId),
}

impl NatsMessageTopic for ChatCommand {
    type Topics = ChatTopics;
}

impl NatsMessageTopic for ChatEvent {
    type Topics = ChatTopics;
}

#[derive(Debug, Clone)]
pub enum ChatCommand {
    Send {
        target: ChatTarget,
        content: Bytes,
        reply_to: Option<u64>,
        nonce: u64,
    },
}

#[derive(Debug, Clone)]
pub enum ChatCommandKind {
    Send = 1,
}

impl ChatCommandKind {
    #[inline]
    pub const fn into_kind(self) -> EnvelopeKind {
        EnvelopeKind::from_command(self as u8)
    }

    #[inline]
    pub const fn from_byte(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Send),
            _ => None,
        }
    }
}

impl ChatCommand {
    #[inline]
    pub const fn kind(&self) -> ChatCommandKind {
        match self {
            Self::Send { .. } => ChatCommandKind::Send,
        }
    }
}

#[derive(Debug, Clone)]
pub enum ChatEvent {
    Typing { target: ChatTarget, user_id: UserId },
    Joined { target: ChatTarget, user_id: UserId },
}

#[derive(Debug, Clone)]
pub enum ChatEventKind {
    Typing = 1,
    Joined = 2,
}

impl ChatEventKind {
    #[inline]
    pub const fn into_kind(self) -> EnvelopeKind {
        EnvelopeKind::from_event(self as u8)
    }

    #[inline]
    pub const fn from_byte(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Typing),
            2 => Some(Self::Joined),
            _ => None,
        }
    }
}

impl ChatEvent {
    #[inline]
    pub const fn kind(&self) -> ChatEventKind {
        match self {
            Self::Typing { .. } => ChatEventKind::Typing,
            Self::Joined { .. } => ChatEventKind::Joined,
        }
    }
}

pub struct Chat;
impl ServiceTypeTrait for Chat {
    const SERVICE: ServiceKind = ServiceKind::new(1);
}

// ============================================================
// EnvelopePayload
// ============================================================

impl EnvelopePayload for ChatCommand {
    type Service = Chat;

    #[inline]
    fn envelope_kind(&self) -> EnvelopeKind {
        self.kind().into_kind()
    }

    fn deserialize_body<'de, D>(kind: EnvelopeKind, d: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
        Self: Sized,
    {
        let code = kind
            .command_byte()
            .ok_or_else(|| serde::de::Error::custom("expected command kind"))?;

        match ChatCommandKind::from_byte(code) {
            Some(ChatCommandKind::Send) => {
                struct __Visitor;
                impl<'de> serde::de::Visitor<'de> for __Visitor {
                    type Value = ChatCommand;
                    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                        f.write_str("ChatCommand::Send body")
                    }
                    fn visit_seq<A: serde::de::SeqAccess<'de>>(
                        self,
                        mut seq: A,
                    ) -> Result<Self::Value, A::Error> {
                        let target: ChatTarget = seq
                            .next_element()?
                            .ok_or_else(|| serde::de::Error::invalid_length(0, &self))?;
                        let content: Bytes = seq
                            .next_element()?
                            .ok_or_else(|| serde::de::Error::invalid_length(1, &self))?;
                        let reply_to: Option<u64> = seq
                            .next_element()?
                            .ok_or_else(|| serde::de::Error::invalid_length(2, &self))?;
                        let nonce: u64 = seq
                            .next_element()?
                            .ok_or_else(|| serde::de::Error::invalid_length(3, &self))?;
                        Ok(ChatCommand::Send {
                            target,
                            content,
                            reply_to,
                            nonce,
                        })
                    }
                }
                d.deserialize_tuple(4, __Visitor)
            }
            None => Err(serde::de::Error::custom(format!(
                "unknown ChatCommand kind: {code}"
            ))),
        }
    }
}

// Serialize — симметрично: тело как tuple, вариант в Envelope.kind
impl serde::Serialize for ChatCommand {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeTuple;
        match self {
            ChatCommand::Send {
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

impl EnvelopePayload for ChatEvent {
    type Service = Chat;

    #[inline]
    fn envelope_kind(&self) -> EnvelopeKind {
        self.kind().into_kind()
    }

    fn deserialize_body<'de, D>(kind: EnvelopeKind, d: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
        Self: Sized,
    {
        let code = kind
            .event_byte()
            .ok_or_else(|| serde::de::Error::custom("expected event kind"))?;

        match ChatEventKind::from_byte(code) {
            Some(ChatEventKind::Typing) => {
                struct __Visitor;
                impl<'de> serde::de::Visitor<'de> for __Visitor {
                    type Value = ChatEvent;
                    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                        f.write_str("ChatEvent::Typing body")
                    }
                    fn visit_seq<A: serde::de::SeqAccess<'de>>(
                        self,
                        mut seq: A,
                    ) -> Result<Self::Value, A::Error> {
                        let target: ChatTarget = seq
                            .next_element()?
                            .ok_or_else(|| serde::de::Error::invalid_length(0, &self))?;
                        let user_id: UserId = seq
                            .next_element()?
                            .ok_or_else(|| serde::de::Error::invalid_length(1, &self))?;
                        Ok(ChatEvent::Typing { target, user_id })
                    }
                }
                d.deserialize_tuple(2, __Visitor)
            }
            Some(ChatEventKind::Joined) => {
                struct __Visitor;
                impl<'de> serde::de::Visitor<'de> for __Visitor {
                    type Value = ChatEvent;
                    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                        f.write_str("ChatEvent::Joined body")
                    }
                    fn visit_seq<A: serde::de::SeqAccess<'de>>(
                        self,
                        mut seq: A,
                    ) -> Result<Self::Value, A::Error> {
                        let target: ChatTarget = seq
                            .next_element()?
                            .ok_or_else(|| serde::de::Error::invalid_length(0, &self))?;
                        let user_id: UserId = seq
                            .next_element()?
                            .ok_or_else(|| serde::de::Error::invalid_length(1, &self))?;
                        Ok(ChatEvent::Joined { target, user_id })
                    }
                }
                d.deserialize_tuple(2, __Visitor)
            }
            None => Err(serde::de::Error::custom(format!(
                "unknown ChatEvent kind: {code}"
            ))),
        }
    }
}

impl serde::Serialize for ChatEvent {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeTuple;
        match self {
            ChatEvent::Typing { target, user_id } => {
                let mut t = s.serialize_tuple(2)?;
                t.serialize_element(target)?;
                t.serialize_element(user_id)?;
                t.end()
            }
            ChatEvent::Joined { target, user_id } => {
                let mut t = s.serialize_tuple(2)?;
                t.serialize_element(target)?;
                t.serialize_element(user_id)?;
                t.end()
            }
        }
    }
}
