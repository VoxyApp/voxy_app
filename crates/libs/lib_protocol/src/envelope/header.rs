// gateway/src/header.rs

use thiserror::Error;

use crate::{
    envelope::EnvelopeKind,
    identifiers::{RequestId, UserId},
    CommandType, EventType, ServiceType,
};

// TODO: Выделить Header трейт и поместить его в Envelope как generic
/// Правильный парсинг заголовка Envelope из MessagePack с префиксом длины
#[derive(Debug)]
pub struct EnvelopeHeader {
    pub request_id: RequestId,
    pub timestamp: i64,
    pub version: u16,
    pub service: ServiceType,
    pub kind: EnvelopeKind,
}

impl EnvelopeHeader {
    /// Парсинг заголовка из полного сообщения (с префиксом длины)
    /// Также возвращается количество прочитанных байт
    pub fn from_bytes(bytes: &[u8]) -> Result<(Self, usize), EnvelopeHeaderError> {
        let mut offset = 0;

        // 2. Читаем array header
        if offset >= bytes.len() {
            return Err(EnvelopeHeaderError::TooShort(offset + 1, bytes.len()));
        }

        match bytes[offset] {
            0x90..=0x9f => {
                offset += 1;
            }
            0xdc => {
                if offset + 3 > bytes.len() {
                    return Err(EnvelopeHeaderError::InsufficientBytes("array16"));
                }
                offset += 3;
            }
            0xdd => {
                if offset + 5 > bytes.len() {
                    return Err(EnvelopeHeaderError::InsufficientBytes("array32"));
                }
                offset += 5;
            }
            b => {
                return Err(EnvelopeHeaderError::InvalidArrayHeader(b));
            }
        }

        // 3. Парсим request_id
        let (request_id, new_offset) = parse_uuid_field::<RequestId>(bytes, offset)?;
        offset = new_offset;

        // 4. Парсим timestamp
        let (timestamp, consumed) = parse_integer(&bytes[offset..])?;
        offset += consumed;

        // 5. Парсим version
        let (version_val, consumed) = parse_integer(&bytes[offset..])?;
        offset += consumed;
        let version = version_val as u16;

        // 6. Парсим service
        let (service_byte, consumed) = parse_integer(&bytes[offset..])?;
        offset += consumed;

        let service = ServiceType::try_from(service_byte as u8)
            .map_err(|_| EnvelopeHeaderError::InvalidServiceType(service_byte as u8))?;

        // 7. Парсим envelope_kind
        let (kind_byte, consumed) = parse_integer(&bytes[offset..])?;
        offset += consumed;

        let envelope_kind = if kind_byte < 128 {
            // Команда
            let cmd = CommandType::try_from(kind_byte as u8)
                .map_err(|_| EnvelopeHeaderError::InvalidCommandType(kind_byte as u8))?;
            EnvelopeKind::Command(cmd)
        } else {
            // Событие
            let evt = EventType::try_from((kind_byte - 128) as u8)
                .map_err(|_| EnvelopeHeaderError::InvalidEventType((kind_byte - 128) as u8))?;
            EnvelopeKind::Event(evt)
        };

        Ok((
            EnvelopeHeader {
                request_id,
                timestamp,
                version,
                service,
                kind: envelope_kind,
            },
            offset,
        ))
    }
}

/// Парсинг UUID поля (bin8 или bin16)
fn parse_uuid_field<T: From<uuid::Uuid>>(
    bytes: &[u8],
    offset: usize,
) -> Result<(T, usize), EnvelopeHeaderError> {
    if offset >= bytes.len() {
        return Err(EnvelopeHeaderError::InsufficientBytes("UUID field"));
    }

    match bytes[offset] {
        0xc4 => {
            // bin8
            let mut pos = offset + 1;

            if pos >= bytes.len() {
                return Err(EnvelopeHeaderError::InsufficientBytes("bin8 length"));
            }

            let len = bytes[pos] as usize;
            pos += 1;

            if len != 16 {
                return Err(EnvelopeHeaderError::InvalidUuidLength(len));
            }

            if pos + 16 > bytes.len() {
                return Err(EnvelopeHeaderError::InsufficientBytes("UUID data"));
            }

            let mut uuid_bytes = [0u8; 16];
            uuid_bytes.copy_from_slice(&bytes[pos..pos + 16]);
            pos += 16;

            let uuid = uuid::Uuid::from_bytes(uuid_bytes);
            Ok((T::from(uuid), pos))
        }
        0xc6 => {
            // bin16
            let mut pos = offset + 1;

            if pos + 2 > bytes.len() {
                return Err(EnvelopeHeaderError::InsufficientBytes("bin16 length"));
            }

            let len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
            pos += 2;

            if len != 16 {
                return Err(EnvelopeHeaderError::InvalidUuidLength(len));
            }

            if pos + 16 > bytes.len() {
                return Err(EnvelopeHeaderError::InsufficientBytes("UUID data"));
            }

            let mut uuid_bytes = [0u8; 16];
            uuid_bytes.copy_from_slice(&bytes[pos..pos + 16]);
            pos += 16;

            let uuid = uuid::Uuid::from_bytes(uuid_bytes);
            Ok((T::from(uuid), pos))
        }
        b => Err(EnvelopeHeaderError::InvalidUuid(format!(
            "expected bin8 or bin16, got 0x{:02x}",
            b
        ))),
    }
}

/// Парсинг optional UUID поля (nil, bin8 или bin16)
fn parse_optional_uuid_field(
    bytes: &[u8],
    offset: usize,
) -> Result<(Option<UserId>, usize), EnvelopeHeaderError> {
    if offset >= bytes.len() {
        return Err(EnvelopeHeaderError::InsufficientBytes(
            "optional UUID field",
        ));
    }

    match bytes[offset] {
        0xc0 => {
            // nil
            Ok((None, offset + 1))
        }
        0xc4 | 0xc6 => {
            // bin8 or bin16
            let (uuid, new_offset) = parse_uuid_field::<UserId>(bytes, offset)?;
            Ok((Some(uuid), new_offset))
        }
        b => Err(EnvelopeHeaderError::InvalidOptionalUuid(b)),
    }
}

/// Парсинг MessagePack integer
fn parse_integer(bytes: &[u8]) -> Result<(i64, usize), EnvelopeHeaderError> {
    if bytes.is_empty() {
        return Err(EnvelopeHeaderError::EmptyInteger);
    }

    match bytes[0] {
        // positive fixint
        0x00..=0x7f => Ok((bytes[0] as i64, 1)),

        // negative fixint
        0xe0..=0xff => Ok((bytes[0] as i8 as i64, 1)),

        // uint8
        0xcc => {
            if bytes.len() < 2 {
                return Err(EnvelopeHeaderError::InsufficientBytes("uint8"));
            }
            Ok((bytes[1] as i64, 2))
        }

        // uint16
        0xcd => {
            if bytes.len() < 3 {
                return Err(EnvelopeHeaderError::InsufficientBytes("uint16"));
            }
            let val = u16::from_be_bytes([bytes[1], bytes[2]]);
            Ok((val as i64, 3))
        }

        // uint32
        0xce => {
            if bytes.len() < 5 {
                return Err(EnvelopeHeaderError::InsufficientBytes("uint32"));
            }
            let val = u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
            Ok((val as i64, 5))
        }

        // uint64
        0xcf => {
            if bytes.len() < 9 {
                return Err(EnvelopeHeaderError::InsufficientBytes("uint64"));
            }
            let val = u64::from_be_bytes([
                bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8],
            ]);
            Ok((val as i64, 9))
        }

        // int8
        0xd0 => {
            if bytes.len() < 2 {
                return Err(EnvelopeHeaderError::InsufficientBytes("int8"));
            }
            Ok((bytes[1] as i8 as i64, 2))
        }

        // int16
        0xd1 => {
            if bytes.len() < 3 {
                return Err(EnvelopeHeaderError::InsufficientBytes("int16"));
            }
            let val = i16::from_be_bytes([bytes[1], bytes[2]]);
            Ok((val as i64, 3))
        }

        // int32
        0xd2 => {
            if bytes.len() < 5 {
                return Err(EnvelopeHeaderError::InsufficientBytes("int32"));
            }
            let val = i32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
            Ok((val as i64, 5))
        }

        // int64
        0xd3 => {
            if bytes.len() < 9 {
                return Err(EnvelopeHeaderError::InsufficientBytes("int64"));
            }
            let val = i64::from_be_bytes([
                bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8],
            ]);
            Ok((val, 9))
        }

        b => Err(EnvelopeHeaderError::InvalidIntegerFormat(b)),
    }
}

/// Ошибки парсинга заголовка
#[derive(Debug, Error)]
pub enum EnvelopeHeaderError {
    #[error("Message too short: expected {0} bytes, got {1}")]
    TooShort(usize, usize),

    #[error("Invalid array header: expected 0x90-0x9f, 0xdc, or 0xdd, got 0x{0:02x}")]
    InvalidArrayHeader(u8),

    #[error("Not enough bytes for {0}")]
    InsufficientBytes(&'static str),

    #[error("Invalid UUID format: {0}")]
    InvalidUuid(String),

    #[error("Invalid UUID length: expected 16, got {0}")]
    InvalidUuidLength(usize),

    #[error("Invalid optional UUID format: expected 0xc0, 0xc4, or 0xc6, got 0x{0:02x}")]
    InvalidOptionalUuid(u8),

    #[error("Invalid integer format at byte 0x{0:02x}")]
    InvalidIntegerFormat(u8),

    #[error("Invalid service type: {0}")]
    InvalidServiceType(u8),

    #[error("Empty bytes for integer")]
    EmptyInteger,

    #[error("Invalid command type: {0}")]
    InvalidCommandType(u8),

    #[error("Invalid event type: {0}")]
    InvalidEventType(u8),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        commands::chat::ChatCommand,
        envelope::EnvelopeKind,
        events::chat::ChatTarget,
        identifiers::{ChannelId, IdUuid, RequestId, UserId},
        Envelope, EventType,
    };
    use bytes::Bytes;
    use serde::{Deserialize, Serialize};

    // ==================== ТЕСТЫ ДЛЯ КОМАНД ====================
    #[test]
    fn test_header_parsing_command() {
        let channel_id = ChannelId::now_v7();
        let request_id = RequestId::now_v7();

        let cmd = ChatCommand::Send {
            target: ChatTarget::Channel(channel_id),
            content: Bytes::from_static(b"Test message"),
            reply_to: None,
            nonce: 12345,
        };

        // Используем EnvelopeKind::Command
        let envelope = Envelope::with_id(
            request_id,
            ServiceType::Chat,
            EnvelopeKind::Command(CommandType::Send), // ← правильно!
            cmd,
        );

        let encoded = crate::encode(&envelope).unwrap();
        let bytes = Bytes::from(encoded);

        let (header, _header_offset) = EnvelopeHeader::from_bytes(&bytes).unwrap();

        assert_eq!(header.request_id, request_id);
        assert_eq!(header.timestamp, envelope.timestamp);
        assert_eq!(header.version, envelope.version);
        assert_eq!(header.service, ServiceType::Chat);

        // Проверяем envelope_kind
        match header.kind {
            EnvelopeKind::Command(cmd) => assert_eq!(cmd, CommandType::Send),
            _ => panic!("Expected command, got event"),
        }
    }

    #[test]
    fn test_header_parsing_command_no_user() {
        let channel_id = ChannelId::now_v7();
        let request_id = RequestId::now_v7();

        let cmd = ChatCommand::Send {
            target: ChatTarget::Channel(channel_id),
            content: Bytes::from_static(b"Test message"),
            reply_to: None,
            nonce: 12345,
        };

        let envelope = Envelope::with_id(
            request_id,
            ServiceType::Chat,
            EnvelopeKind::Command(CommandType::Send),
            cmd,
        );

        let encoded = crate::encode(&envelope).unwrap();
        let bytes = Bytes::from(encoded);

        let (header, _header_offset) = EnvelopeHeader::from_bytes(&bytes).unwrap();

        assert_eq!(header.request_id, request_id);
        assert_eq!(header.timestamp, envelope.timestamp);
        assert_eq!(header.version, envelope.version);
        assert_eq!(header.service, ServiceType::Chat);

        match header.kind {
            EnvelopeKind::Command(cmd) => assert_eq!(cmd, CommandType::Send),
            _ => panic!("Expected command"),
        }
    }

    // ==================== ТЕСТЫ ДЛЯ СОБЫТИЙ ====================
    #[test]
    #[cfg(feature = "events")]
    fn test_header_parsing_event() {
        use crate::events::chat::ChatEvent;

        let channel_id = ChannelId::now_v7();
        let request_id = RequestId::now_v7();

        // Создаем событие (ChatEvent нужно импортировать)
        let event = ChatEvent::Typing {
            target: ChatTarget::Channel(channel_id),
            user_id: UserId::now_v7(),
        };

        // Используем EnvelopeKind::Event
        let envelope = Envelope::with_id(
            request_id,
            ServiceType::Chat,
            EnvelopeKind::Event(EventType::Typing),
            event,
        );

        let encoded = crate::encode(&envelope).unwrap();
        let bytes = Bytes::from(encoded);

        let (header, _header_offset) = EnvelopeHeader::from_bytes(&bytes).unwrap();

        assert_eq!(header.request_id, request_id);
        assert_eq!(header.timestamp, envelope.timestamp);
        assert_eq!(header.version, envelope.version);
        assert_eq!(header.service, ServiceType::Chat);

        // Проверяем envelope_kind
        match header.kind {
            EnvelopeKind::Event(evt) => assert_eq!(evt, EventType::Typing),
            _ => panic!("Expected event, got command"),
        }
    }

    #[test]
    #[cfg(feature = "events")]
    fn test_header_parsing_event_no_user() {
        use crate::events::chat::ChatEvent;

        let channel_id = ChannelId::now_v7();
        let request_id = RequestId::now_v7();

        let event = ChatEvent::Typing {
            target: ChatTarget::Channel(channel_id),
            user_id: UserId::now_v7(),
        };

        let envelope = Envelope::with_id(
            request_id,
            ServiceType::Chat,
            EnvelopeKind::Event(EventType::Typing),
            event,
        );

        let encoded = crate::encode(&envelope).unwrap();
        let bytes = Bytes::from(encoded);

        let (header, _header_offset) = EnvelopeHeader::from_bytes(&bytes).unwrap();

        assert_eq!(header.request_id, request_id);
        assert_eq!(header.timestamp, envelope.timestamp);
        assert_eq!(header.version, envelope.version);
        assert_eq!(header.service, ServiceType::Chat);

        match header.kind {
            EnvelopeKind::Event(evt) => assert_eq!(evt, EventType::Typing),
            _ => panic!("Expected event"),
        }
    }

    // ==================== ТЕСТ СКОРОСТИ (обновленный) ====================
    #[test]
    fn test_parse_speed_comparison() {
        let channel_id = ChannelId::now_v7();

        let cmd = ChatCommand::Send {
            target: ChatTarget::Channel(channel_id),
            content: Bytes::from_static(b"Test message"),
            reply_to: None,
            nonce: 12345,
        };

        let envelope = Envelope::new(
            ServiceType::Chat,
            EnvelopeKind::Command(CommandType::Send),
            cmd,
        );

        let encoded = crate::encode(&envelope).unwrap();
        let bytes = Bytes::from(encoded);

        println!("\n📊 ТЕСТ СКОРОСТИ ПАРСИНГА");
        println!("────────────────────────────────");
        println!("Размер сообщения: {} байт", bytes.len());
        println!("────────────────────────────────");

        // Полный парсинг
        const ITERATIONS: u32 = 100_000;

        let start = std::time::Instant::now();
        for _ in 0..ITERATIONS {
            let msg = crate::decode::<Envelope<ChatCommand>>(&bytes).unwrap();
            assert_eq!(msg.payload.channel_id(), Some(channel_id));
        }
        let full_duration = start.elapsed();

        let full_per_op = full_duration / ITERATIONS;
        println!(
            "📦 ПОЛНЫЙ ПАРСИНГ: {:?} ({} ns)",
            full_per_op,
            full_per_op.as_nanos()
        );

        // Только заголовок
        let start = std::time::Instant::now();
        for _ in 0..ITERATIONS {
            let (header, _header_offset) = EnvelopeHeader::from_bytes(&bytes).unwrap();
            assert_eq!(header.request_id, envelope.request_id);
        }
        let header_duration = start.elapsed();

        let header_per_op = header_duration / ITERATIONS;
        println!(
            "🔍 ТОЛЬКО ЗАГОЛОВОК: {:?} ({} ns)",
            header_per_op,
            header_per_op.as_nanos()
        );

        let speedup = full_per_op.as_nanos() as f64 / header_per_op.as_nanos() as f64;
        println!("📈 УСКОРЕНИЕ: {:.1}x", speedup);

        assert!(header_per_op < full_per_op);
    }
}
