//! Единый конверт для всех сообщений.

#[cfg(test)]
mod test;

mod header;

pub mod kind;
pub mod payload;
pub mod service;

pub use header::{EnvelopeHeader, EnvelopeHeaderError};
pub use kind::EnvelopeKind;
pub use payload::EnvelopePayload;
pub use service::Service;

use crate::identifiers::{IdUuid, RequestId};
use crate::types::ServiceType;
use bytes::Bytes;
use lib_utils::time::Timestamp;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use std::marker::PhantomData;

pub(crate) use payload::PayloadSeed;

/// Единый конверт для всех сообщений.
///
/// `service` + `kind` (u16) — пара в заголовке. Payload сериализуется
/// **без тега варианта** — вариант однозначно определяется `kind` из header'а.
#[derive(Debug, Clone)]
pub struct Envelope<T> {
    pub request_id: RequestId,
    pub timestamp: Timestamp,
    pub version: u16,
    pub service: ServiceType,
    pub kind: EnvelopeKind,
    pub payload: T,
}

// ============================================================
// Типизированные конструкторы (T: EnvelopePayload)
// ============================================================

impl<T: EnvelopePayload> Envelope<T> {
    /// Создать конверт: `service` и `kind` берутся из payload'а.
    pub fn new(payload: T) -> Self {
        Self {
            request_id: RequestId::now_v7(),
            timestamp: Timestamp::now(),
            version: crate::PROTOCOL_VERSION,
            service: T::SERVICE,
            kind: payload.envelope_kind(),
            payload,
        }
    }

    /// Создать с конкретным `request_id`.
    pub fn with_id(request_id: RequestId, payload: T) -> Self {
        Self {
            request_id,
            timestamp: Timestamp::now(),
            version: crate::PROTOCOL_VERSION,
            service: T::SERVICE,
            kind: payload.envelope_kind(),
            payload,
        }
    }
}

// ============================================================
// Общие конструкторы
// ============================================================

impl<T> Envelope<T> {
    pub fn from_header(header: EnvelopeHeader, payload: T) -> Self {
        Self {
            request_id: header.request_id,
            timestamp: header.timestamp,
            version: header.version,
            service: header.service,
            kind: header.kind,
            payload,
        }
    }

    #[inline(always)]
    pub fn age(&self) -> lib_utils::time::Duration {
        self.timestamp.age()
    }

    pub fn into_response<U>(&self, payload: U) -> Envelope<U> {
        Envelope {
            request_id: self.request_id,
            timestamp: Timestamp::now(),
            version: crate::PROTOCOL_VERSION,
            service: self.service,
            kind: self.kind,
            payload,
        }
    }
}

// ============================================================
// Bytes-разбор (pass-through)
// ============================================================

impl Envelope<Bytes> {
    pub fn split(bytes: &Bytes) -> Result<(EnvelopeHeader, Bytes), EnvelopeHeaderError> {
        let (header, header_size) = EnvelopeHeader::from_bytes(bytes)?;
        let payload = bytes.slice(header_size..);
        Ok((header, payload))
    }

    pub fn from_raw_bytes(bytes: &Bytes) -> Result<Self, EnvelopeHeaderError> {
        let (header, header_size) = EnvelopeHeader::from_bytes(bytes)?;
        let payload = bytes.slice(header_size..);
        Ok(Self::from_header(header, payload))
    }
}

// ============================================================
// Serialize
// ============================================================

const FIELDS: &[&str] = &[
    "request_id",
    "timestamp",
    "version",
    "service",
    "kind",
    "payload",
];

impl<T: Serialize> Serialize for Envelope<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut s = serializer.serialize_struct("Envelope", 6)?;
        s.serialize_field(FIELDS[0], &self.request_id)?;
        s.serialize_field(FIELDS[1], &self.timestamp)?;
        s.serialize_field(FIELDS[2], &self.version)?;
        s.serialize_field(FIELDS[3], &self.service)?;
        s.serialize_field(FIELDS[4], &self.kind)?;
        s.serialize_field(FIELDS[5], &self.payload)?;
        s.end()
    }
}

// ============================================================
// Deserialize (требует EnvelopePayload — kind передаётся в payload)
// ============================================================

impl<'de, T: EnvelopePayload> Deserialize<'de> for Envelope<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);

        impl<'de, T: EnvelopePayload> de::Visitor<'de> for V<T> {
            type Value = Envelope<T>;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("struct Envelope")
            }

            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Envelope<T>, A::Error> {
                let request_id: RequestId = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(0, &self))?;
                let timestamp: Timestamp = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(1, &self))?;
                let version: u16 = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(2, &self))?;
                let service: ServiceType = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(3, &self))?;
                let kind: EnvelopeKind = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(4, &self))?;

                let payload = seq
                    .next_element_seed(PayloadSeed {
                        kind,
                        _marker: PhantomData,
                    })?
                    .ok_or_else(|| de::Error::invalid_length(5, &self))?;

                Ok(Envelope {
                    request_id,
                    timestamp,
                    version,
                    service,
                    kind,
                    payload,
                })
            }

            fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Envelope<T>, A::Error> {
                let mut request_id: Option<RequestId> = None;
                let mut timestamp: Option<Timestamp> = None;
                let mut version: Option<u16> = None;
                let mut service: Option<ServiceType> = None;
                let mut kind: Option<EnvelopeKind> = None;
                let mut payload: Option<T> = None;

                while let Some(key) = map.next_key::<&str>()? {
                    match key {
                        "request_id" => request_id = Some(map.next_value()?),
                        "timestamp" => timestamp = Some(map.next_value()?),
                        "version" => version = Some(map.next_value()?),
                        "service" => service = Some(map.next_value()?),
                        "kind" => kind = Some(map.next_value()?),
                        "payload" => {
                            let k = kind.ok_or_else(|| {
                                de::Error::custom(
                                    "payload encountered before kind; \
                                     kind must be serialized before payload",
                                )
                            })?;
                            payload = Some(map.next_value_seed(PayloadSeed {
                                kind: k,
                                _marker: PhantomData,
                            })?);
                        }
                        _ => {
                            let _: de::IgnoredAny = map.next_value()?;
                        }
                    }
                }

                Ok(Envelope {
                    request_id: request_id.ok_or_else(|| de::Error::missing_field("request_id"))?,
                    timestamp: timestamp.ok_or_else(|| de::Error::missing_field("timestamp"))?,
                    version: version.ok_or_else(|| de::Error::missing_field("version"))?,
                    service: service.ok_or_else(|| de::Error::missing_field("service"))?,
                    kind: kind.ok_or_else(|| de::Error::missing_field("kind"))?,
                    payload: payload.ok_or_else(|| de::Error::missing_field("payload"))?,
                })
            }
        }

        deserializer.deserialize_struct("Envelope", FIELDS, V(PhantomData))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{decode, encode};
    use crate::envelope::test::{
        ChatCommand, ChatCommandType, ChatEvent, ChatEventType, ChatTarget,
    };
    use crate::identifiers::{ChannelId, IdUuid};
    use crate::{PROTOCOL_VERSION, types::ServiceType};
    use bytes::Bytes;

    #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
    struct TestPayload {
        id: u32,
        name: String,
    }

    #[test]
    fn test_envelope_new_from_command() {
        let channel_id = ChannelId::new_v4();
        let cmd = ChatCommand::Send {
            target: ChatTarget::Channel(channel_id),
            content: Bytes::from_static(b"hi"),
            reply_to: None,
            nonce: 1,
        };

        let envelope = Envelope::new(cmd);

        assert_eq!(envelope.service, ServiceType::Chat);
        assert_eq!(
            envelope.kind,
            EnvelopeKind::from_command(ChatCommandType::Send as u8)
        );
        assert!(envelope.kind.is_command());
        assert_eq!(envelope.version, PROTOCOL_VERSION);
    }

    #[test]
    fn test_envelope_new_from_event() {
        let channel_id = ChannelId::new_v4();
        let event = ChatEvent::Typing {
            target: ChatTarget::Channel(channel_id),
            user_id: crate::identifiers::UserId::new_v4(),
        };

        let envelope = Envelope::new(event);

        assert_eq!(envelope.service, ServiceType::Chat);
        assert_eq!(
            envelope.kind,
            EnvelopeKind::from_event(ChatEventType::Typing as u8)
        );
        assert!(envelope.kind.is_event());
    }

    #[test]
    fn test_envelope_with_id_from_command() {
        let request_id = RequestId::new_v4();
        let channel_id = ChannelId::new_v4();
        let cmd = ChatCommand::Send {
            target: ChatTarget::Channel(channel_id),
            content: Bytes::from_static(b"hi"),
            reply_to: None,
            nonce: 1,
        };

        let envelope = Envelope::with_id(request_id, cmd);

        assert_eq!(envelope.request_id, request_id);
        assert_eq!(
            envelope.kind,
            EnvelopeKind::from_command(ChatCommandType::Send as u8)
        );
    }

    #[test]
    fn test_envelope_age() {
        let cmd = ChatCommand::Echo {
            content: Bytes::from_static(b"x"),
        };
        let envelope = Envelope::new(cmd);
        assert!(envelope.age().as_micros() < 10_000_000);
    }

    #[test]
    fn test_envelope_into_response() {
        let cmd = ChatCommand::Echo {
            content: Bytes::from_static(b"x"),
        };
        let envelope = Envelope::new(cmd);
        let request_id = envelope.request_id;
        let kind = envelope.kind;

        let response = envelope.into_response(TestPayload {
            id: 6,
            name: "y".to_string(),
        });

        assert_eq!(response.request_id, request_id);
        assert_eq!(response.service, ServiceType::Chat);
        assert_eq!(response.kind, kind);
        assert_eq!(response.payload.id, 6);
    }

    #[test]
    fn test_envelope_roundtrip_command() {
        let channel_id = ChannelId::new_v4();
        let cmd = ChatCommand::Send {
            target: ChatTarget::Channel(channel_id),
            content: Bytes::from_static(b"Test message"),
            reply_to: None,
            nonce: 67890,
        };

        let original = Envelope::new(cmd);
        let encoded = encode(&original).expect("Encoding failed");
        let decoded: Envelope<ChatCommand> = decode(&encoded).expect("Decoding failed");

        assert_eq!(decoded.request_id, original.request_id);
        assert_eq!(decoded.service, original.service);
        assert_eq!(decoded.kind, original.kind);
        assert_eq!(decoded.timestamp, original.timestamp);
        assert_eq!(decoded.version, original.version);

        match decoded.payload {
            ChatCommand::Send {
                target,
                content,
                nonce,
                ..
            } => {
                assert_eq!(target.channel_id(), Some(channel_id));
                assert_eq!(content, "Test message");
                assert_eq!(nonce, 67890);
            }
            _ => panic!("Wrong command type"),
        }
    }

    #[test]
    fn test_envelope_roundtrip_event() {
        let channel_id = ChannelId::new_v4();
        let event = ChatEvent::Typing {
            target: ChatTarget::Channel(channel_id),
            user_id: crate::identifiers::UserId::new_v4(),
        };

        let original = Envelope::new(event);
        let encoded = encode(&original).expect("Encoding failed");
        let decoded: Envelope<ChatEvent> = decode(&encoded).expect("Decoding failed");

        assert_eq!(decoded.request_id, original.request_id);
        assert_eq!(decoded.service, original.service);
        assert_eq!(decoded.kind, original.kind);
    }

    #[test]
    fn test_envelope_bytes_passthrough() {
        let channel_id = ChannelId::new_v4();
        let cmd = ChatCommand::Send {
            target: ChatTarget::Channel(channel_id),
            content: Bytes::from_static(b"x"),
            reply_to: None,
            nonce: 1,
        };
        let envelope = Envelope::new(cmd);
        let encoded = encode(&envelope).unwrap();
        let bytes = Bytes::from(encoded);

        let raw = Envelope::<Bytes>::from_raw_bytes(&bytes).unwrap();

        assert_eq!(raw.service, ServiceType::Chat);
        assert_eq!(
            raw.kind,
            EnvelopeKind::from_command(ChatCommandType::Send as u8)
        );
        assert!(raw.kind.is_command());
        assert_eq!(raw.kind.command_byte(), Some(ChatCommandType::Send as u8));
    }
}
