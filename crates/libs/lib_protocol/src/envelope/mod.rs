//! Единый конверт для всех сообщений

mod header;

use bytes::Bytes;
use chrono::Utc;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use super::identifiers::RequestId;
use crate::{CommandType, EventType, types::ServiceType};

pub use header::{EnvelopeHeader, EnvelopeHeaderError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvelopeKind {
    Command(CommandType),
    Event(EventType),
}

impl Serialize for EnvelopeKind {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let byte = match self {
            // Команды: 0-127
            EnvelopeKind::Command(cmd) => *cmd as u8,
            // События: 128-255
            EnvelopeKind::Event(evt) => 128 + *evt as u8,
        };
        serializer.serialize_u8(byte)
    }
}

impl<'de> Deserialize<'de> for EnvelopeKind {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let byte = u8::deserialize(deserializer)?;

        if byte < 128 {
            // Команда
            let cmd = CommandType::try_from(byte)
                .map_err(|_| serde::de::Error::custom(format!("Invalid command type: {}", byte)))?;
            Ok(EnvelopeKind::Command(cmd))
        } else {
            // Событие
            let evt = EventType::try_from(byte - 128).map_err(|_| {
                serde::de::Error::custom(format!("Invalid event type: {}", byte - 128))
            })?;
            Ok(EnvelopeKind::Event(evt))
        }
    }
}

/// Единый конверт для всех сообщений
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Envelope<T> {
    /// Уникальный ID запроса
    pub request_id: RequestId,

    /// Временная метка (микросекунды)
    pub timestamp: i64,

    /// Версия протокола
    pub version: u16,

    /// Тип сервиса для маршрутизации
    pub service: ServiceType,

    /// Тип содержимого
    pub kind: EnvelopeKind,

    /// Само сообщение
    pub payload: T,
}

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

impl<T> Envelope<T> {
    /// Создать новый конверт
    pub fn new(service: ServiceType, envelope_kind: EnvelopeKind, payload: T) -> Self {
        Self {
            request_id: Uuid::now_v7().into(),
            timestamp: Utc::now().timestamp_micros(),
            version: super::PROTOCOL_VERSION,
            service,
            kind: envelope_kind,
            payload,
        }
    }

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

    /// Создать с конкретным request_id (для ответов)
    pub fn with_id(
        request_id: RequestId,
        service: ServiceType,
        envelope_kind: EnvelopeKind,
        payload: T,
    ) -> Self {
        Self {
            request_id,
            timestamp: Utc::now().timestamp_micros(),
            version: super::PROTOCOL_VERSION,
            service,
            kind: envelope_kind,
            payload,
        }
    }

    /// Получить возраст сообщения в микросекундах
    pub fn age(&self) -> i64 {
        Utc::now().timestamp_micros() - self.timestamp
    }

    /// Преобразовать в ответ с тем же request_id
    pub fn into_response<U>(&self, payload: U) -> Envelope<U> {
        Envelope {
            request_id: self.request_id,
            timestamp: Utc::now().timestamp_micros(),
            version: super::PROTOCOL_VERSION,
            service: self.service,
            kind: self.kind,
            payload,
        }
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;

    #[cfg(feature = "commands")]
    use crate::events::chat::{ChatEvent, ChatTarget};
    #[cfg(feature = "commands")]
    use crate::identifiers::UserId;

    use super::*;
    use crate::PROTOCOL_VERSION;
    use crate::codec::{decode, encode};
    use crate::commands::chat::ChatCommand;
    use crate::identifiers::{ChannelId, IdUuid};

    // Простая структура для тестов
    #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
    struct TestPayload {
        id: u32,
        name: String,
    }

    // ==================== ТЕСТЫ ДЛЯ КОМАНД ====================
    #[test]
    fn test_envelope_create_command() {
        let payload = TestPayload {
            id: 42,
            name: "test".to_string(),
        };
        let kind = EnvelopeKind::Command(CommandType::Create);

        let envelope = Envelope::new(ServiceType::Chat, kind, payload.clone());

        assert_eq!(envelope.service, ServiceType::Chat);
        assert_eq!(envelope.kind, kind);
        assert_eq!(envelope.payload.id, 42);
        assert_eq!(envelope.payload.name, "test");
        assert_eq!(envelope.version, PROTOCOL_VERSION);
        assert!(envelope.timestamp > 0);
    }

    #[test]
    fn test_envelope_with_id_command() {
        let request_id = RequestId::new_v4();
        let payload = TestPayload {
            id: 100,
            name: "specific".to_string(),
        };
        let kind = EnvelopeKind::Command(CommandType::Create);

        let envelope = Envelope::with_id(request_id, ServiceType::Chat, kind, payload);

        assert_eq!(envelope.request_id, request_id);
        assert_eq!(envelope.kind, kind);
        assert_eq!(envelope.service, ServiceType::Chat);
        assert_eq!(envelope.payload.id, 100);
    }

    // ==================== ТЕСТЫ ДЛЯ СОБЫТИЙ ====================
    #[test]
    #[cfg(feature = "commands")]
    fn test_envelope_create_event() {
        let user_id = UserId::new_v4();
        let channel_id = ChannelId::new_v4();

        let payload = ChatEvent::Typing {
            target: ChatTarget::Channel(channel_id),
            user_id,
        };
        let kind = EnvelopeKind::Event(EventType::Typing);

        let envelope = Envelope::new(ServiceType::Chat, kind, payload);

        assert_eq!(envelope.service, ServiceType::Chat);
        assert_eq!(envelope.kind, kind);
        assert!(matches!(envelope.payload, ChatEvent::Typing { .. }));
        assert_eq!(envelope.version, PROTOCOL_VERSION);
    }

    #[test]
    #[cfg(feature = "commands")]
    fn test_envelope_with_id_event() {
        let request_id = RequestId::new_v4();
        let user_id = UserId::new_v4();
        let channel_id = ChannelId::new_v4();

        let payload = ChatEvent::Typing {
            target: ChatTarget::Channel(channel_id),
            user_id,
        };
        let kind = EnvelopeKind::Event(EventType::Typing);

        let envelope = Envelope::with_id(request_id, ServiceType::Chat, kind, payload);

        assert_eq!(envelope.request_id, request_id);
        assert_eq!(envelope.kind, kind);
        assert_eq!(envelope.service, ServiceType::Chat);
    }

    #[test]
    fn test_envelope_age() {
        let payload = TestPayload {
            id: 1,
            name: "age".to_string(),
        };
        let kind = EnvelopeKind::Command(CommandType::Create);

        let envelope = Envelope::new(ServiceType::Chat, kind, payload);

        let age = envelope.age();
        assert!(age >= 0 && age < 10_000_000);
    }

    #[test]
    fn test_envelope_into_response() {
        let payload = TestPayload {
            id: 5,
            name: "original".to_string(),
        };
        let kind = EnvelopeKind::Command(CommandType::Create);

        let envelope = Envelope::new(ServiceType::Chat, kind, payload);
        let request_id = envelope.request_id;

        let response_payload = TestPayload {
            id: 6,
            name: "response".to_string(),
        };

        let time = envelope.timestamp;
        let response = envelope.into_response(response_payload.clone());

        assert_eq!(response.request_id, request_id);
        assert_eq!(response.service, ServiceType::Chat);
        assert_eq!(response.kind, kind);
        assert_eq!(response.payload.id, 6);
        assert_eq!(response.payload.name, "response");
        assert!(response.timestamp >= time);
    }

    #[test]
    fn test_envelope_with_chat_command() {
        let channel_id = ChannelId::new_v4();

        let cmd = ChatCommand::Send {
            target: ChatTarget::Channel(channel_id),
            content: Bytes::from_static(b"Test message"),
            reply_to: None,
            nonce: 12345,
        };
        let kind = EnvelopeKind::Command(CommandType::Send);

        let envelope = Envelope::new(ServiceType::Chat, kind, cmd);

        match envelope.payload {
            ChatCommand::Send {
                content,
                nonce,
                target,
                reply_to: _reply_to,
            } => {
                assert_eq!(target.channel_id(), Some(channel_id));
                assert_eq!(content, "Test message");
                assert_eq!(nonce, 12345);
            }
            _ => panic!("Wrong command type"),
        }
    }

    #[test]
    #[cfg(feature = "commands")]
    fn test_envelope_with_chat_event() {
        let channel_id = ChannelId::new_v4();
        let user_id = UserId::new_v4();

        let event = ChatEvent::Typing {
            target: ChatTarget::Channel(channel_id),
            user_id,
        };
        let kind = EnvelopeKind::Event(EventType::Typing);

        let envelope = Envelope::new(ServiceType::Chat, kind, event);

        match envelope.payload {
            ChatEvent::Typing {
                target,
                user_id: uid,
            } => {
                assert_eq!(target.channel_id(), Some(channel_id));
                assert_eq!(uid, user_id);
            }
            _ => panic!("Wrong event type"),
        }
    }

    #[test]
    fn test_envelope_encoding_decoding_compact_command() {
        let channel_id = ChannelId::new_v4();

        let cmd = ChatCommand::Send {
            target: ChatTarget::Channel(channel_id),
            content: Bytes::from_static(b"Test message"),
            reply_to: None,
            nonce: 67890,
        };
        let kind = EnvelopeKind::Command(CommandType::Send);

        let original = Envelope::new(ServiceType::Chat, kind, cmd);

        let encoded = encode(&original).expect("Encoding failed");
        println!("Compact encoded size: {} bytes", encoded.len());

        let decoded: Envelope<ChatCommand> = decode(&encoded).expect("Decoding failed");

        assert_eq!(decoded.request_id, original.request_id);
        assert_eq!(decoded.service, original.service);
        assert_eq!(decoded.timestamp, original.timestamp);
        assert_eq!(decoded.version, original.version);
        assert_eq!(decoded.kind, kind);

        match decoded.payload {
            ChatCommand::Send {
                target,
                content,
                reply_to: _reply_to,
                nonce,
            } => {
                assert_eq!(target.channel_id(), Some(channel_id));
                assert_eq!(content, "Test message");
                assert_eq!(nonce, 67890);
            }
            _ => panic!("Wrong command type"),
        }
    }

    #[test]
    #[cfg(feature = "commands")]
    fn test_envelope_encoding_decoding_compact_event() {
        let channel_id = ChannelId::new_v4();
        let user_id = UserId::new_v4();

        let event = ChatEvent::Typing {
            target: ChatTarget::Channel(channel_id),
            user_id,
        };
        let kind = EnvelopeKind::Event(EventType::Typing);

        let original = Envelope::new(ServiceType::Chat, kind, event);

        let encoded = encode(&original).expect("Encoding failed");
        println!("Compact encoded size: {} bytes", encoded.len());

        let decoded: Envelope<ChatEvent> = decode(&encoded).expect("Decoding failed");

        assert_eq!(decoded.request_id, original.request_id);
        assert_eq!(decoded.service, original.service);
        assert_eq!(decoded.timestamp, original.timestamp);
        assert_eq!(decoded.version, original.version);
        assert_eq!(decoded.kind, kind);

        match decoded.payload {
            ChatEvent::Typing {
                target,
                user_id: uid,
            } => {
                assert_eq!(target.channel_id(), Some(channel_id));
                assert_eq!(uid, user_id);
            }
            _ => panic!("Wrong event type"),
        }
    }

    #[test]
    fn test_envelope_with_none_user() {
        let channel_id = ChannelId::new_v4();

        let cmd = ChatCommand::Send {
            target: ChatTarget::Channel(channel_id),
            content: Bytes::from_static(b"Test message"),
            reply_to: None,
            nonce: 12345,
        };
        let kind = EnvelopeKind::Command(CommandType::Send);

        let original = Envelope::new(ServiceType::Chat, kind, cmd);

        let encoded = encode(&original).expect("Encoding failed");
        let decoded: Envelope<ChatCommand> = decode(&encoded).expect("Decoding failed");

        assert_eq!(decoded.kind, kind);
    }

    #[test]
    fn test_envelope_roundtrip_performance() {
        use lib_utils::time::Instant;

        let channel_id = ChannelId::new_v4();

        let cmd = ChatCommand::Send {
            target: ChatTarget::Channel(channel_id),
            content: Bytes::from_static(b"Perfomance test"),
            reply_to: None,
            nonce: 99999,
        };
        let kind = EnvelopeKind::Command(CommandType::Send);

        let original = Envelope::new(ServiceType::Chat, kind, cmd);

        let iterations = 10_000;
        let start = Instant::now();

        for _ in 0..iterations {
            let encoded = encode(&original).expect("Encoding failed");
            let _decoded: Envelope<ChatCommand> = decode(&encoded).expect("Decoding failed");
        }

        let duration = start.elapsed();
        println!("Time for {} iterations: {:?}", iterations, duration);
        println!("Average per operation: {:?}", duration / iterations);
    }

    #[test]
    fn test_envelope_size_comparison() {
        let channel_id = ChannelId::new_v4();

        let cmd = ChatCommand::Send {
            target: ChatTarget::Channel(channel_id),
            content: Bytes::from_static(b"Size comparison test"),
            reply_to: None,
            nonce: 123456,
        };
        let kind = EnvelopeKind::Command(CommandType::Send);

        let envelope = Envelope::new(ServiceType::Chat, kind, cmd);

        let compact = encode(&envelope).expect("Compact encoding failed");
        let named = rmp_serde::to_vec_named(&envelope).expect("Named encoding failed");

        println!("Compact format size: {} bytes", compact.len());
        println!("Named format size: {} bytes", named.len());
        println!("Difference: {} bytes", named.len() - compact.len());
        println!(
            "Compact is {:.1}% smaller",
            100.0 * (named.len() - compact.len()) as f64 / named.len() as f64
        );

        assert!(compact.len() <= named.len());
    }
}
