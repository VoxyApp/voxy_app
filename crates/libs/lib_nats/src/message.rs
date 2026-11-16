// ./src/message.rs
use std::marker::PhantomData;

use bytes::Bytes;
use lib_protocol::{
    Envelope, Message,
    envelope::{EnvelopePayload, ServiceKind},
    identifiers::{ConnectionId, IdUuid, SessionId, StreamId, UserId},
    uuid,
};
use serde::Serialize;
use serde_repr::{Deserialize_repr, Serialize_repr};
use thiserror::Error;

// ============================================================
// NatsHeaderError
// ============================================================

/// Ошибки парсинга заголовка `NatsMessage`.
///
/// Отдельно от `EnvelopeHeaderError` (который парсит `Envelope`) — у
/// `NatsMessage` свой wire-формат, свои поля и свои варианты ошибок.
#[derive(Debug, Error)]
pub enum NatsHeaderError {
    #[error("Message too short: expected {0} bytes, got {1}")]
    TooShort(usize, usize),

    #[error("Invalid array header: expected 0x90-0x9f, 0xdc, or 0xdd, got 0x{0:02x}")]
    InvalidArrayHeader(u8),

    #[error("Not enough bytes for {0}")]
    InsufficientBytes(&'static str),

    #[error("Invalid UUID format: {0}")]
    InvalidUuid(String),

    #[error("Invalid integer format at byte 0x{0:02x}")]
    InvalidIntegerFormat(u8),

    #[error("Empty bytes for integer")]
    EmptyInteger,

    #[error("Invalid service type: {0}")]
    InvalidServiceType(u8),

    #[error("Invalid message type: expected 0 (Command) or 1 (Event), got {0}")]
    InvalidMessageType(u8),

    #[error("Invalid recipient type: {0}")]
    InvalidRecipientType(u8),

    #[error("Invalid sender tag: {0}")]
    InvalidSenderTag(u8),

    /// Внутренний `Envelope` (payload NatsMessage) не смог разобрать
    /// даже заголовок — скорее всего, payload не является Envelope.
    #[error("Inner envelope header error: {0}")]
    InvalidEnvelopeHeader(String),
}

// ============================================================
// MessageState / типы состояний
// ============================================================

pub trait MessageState: std::fmt::Debug + Clone + Send + Sync + 'static {}

#[derive(Debug, Clone)]
pub struct Core;

#[allow(unused)]
#[derive(Debug, Clone)]
pub struct JetStream {
    ctx: async_nats::jetstream::Context,
    stream_name: String,
    consumer_name: String,
}

impl JetStream {
    pub fn new(
        ctx: async_nats::jetstream::Context,
        stream_name: String,
        consumer_name: String,
    ) -> Self {
        Self {
            ctx,
            stream_name,
            consumer_name,
        }
    }
}

impl MessageState for Core {}
impl MessageState for JetStream {}

// ============================================================
// NatsMessageType / RecipientId / SenderId
// ============================================================

#[derive(Debug, Clone, Copy, Serialize_repr, Deserialize_repr, PartialEq, Eq)]
#[repr(u8)]
pub enum NatsMessageType {
    Command = 0,
    Event = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecipientId {
    Broadcast,
    ConnectionId(ConnectionId),
    UserId(UserId),
    SessionId(SessionId),
    StreamId(StreamId),
}

impl RecipientId {
    #[inline(always)]
    pub fn user_id(&self) -> Option<UserId> {
        match self {
            RecipientId::UserId(id) => Some(*id),
            RecipientId::ConnectionId(cid) => Some(cid.user_id()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenderId {
    None,
    User(UserId),
    Service(ServiceKind),
    System,
}

impl SenderId {
    #[inline(always)]
    pub fn user_id(&self) -> Option<UserId> {
        match self {
            SenderId::User(id) => Some(*id),
            _ => None,
        }
    }
}

// ========== MessagePack теги для SenderId ==========
//
// Формат сериализации:
//   None          -> 0x00                              (1 байт)
//   System        -> 0x03                              (1 байт)
//   User(uuid)    -> 0x92 0x01 0xc4 0x10 <16 bytes>    (20 байт)
//   Service(svc)  -> 0x92 0x02 <svc u16>               (4 байта)
//
// 0x92 = MessagePack fixarray(2)
//
const SENDER_TAG_USER: u8 = 0x01;
const SENDER_TAG_SERVICE: u8 = 0x02;

impl Serialize for SenderId {
    #[inline]
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeTuple;
        match self {
            SenderId::None => serializer.serialize_u8(0x00),
            SenderId::System => serializer.serialize_u8(0x03),
            SenderId::User(id) => {
                let mut seq = serializer.serialize_tuple(2)?;
                seq.serialize_element(&SENDER_TAG_USER)?;
                seq.serialize_element(id)?;
                seq.end()
            }
            SenderId::Service(svc) => {
                let mut seq = serializer.serialize_tuple(2)?;
                seq.serialize_element(&SENDER_TAG_SERVICE)?;
                seq.serialize_element(&svc.raw())?;
                seq.end()
            }
        }
    }
}

// ============================================================
// NatsMessage
// ============================================================
//
// Обёртка над `Message<T>` (= `Envelope<T>` + wire-bytes), добавляющая
// метаинформацию для роутинга на NATS-уровне.
//
// Два параметра состояния:
// - `T = Bytes` (по умолчанию) — после `from_bytes`: Envelope разобран
//   ТОЛЬКО по заголовку, полный payload лежит в `message.data` и
//   декодируется лениво через `decode::<T>()`.
// - `T: EnvelopePayload` — после `decode`: payload полностью типизирован.
//
// `S` — Core или JetStream (наличие ack-контекста).

#[derive(Debug, Clone)]
pub struct NatsMessage<T, S: MessageState = Core> {
    // --- метаинформация роутинга (NATS-уровень) ---
    pub target: ServiceKind,
    pub sender: SenderId,
    pub recipient: RecipientId,
    pub msg_type: NatsMessageType,

    // --- сообщение: Envelope + wire-bytes ---
    pub message: Message<T>,

    js_msg: Option<async_nats::jetstream::Message>,
    _state: PhantomData<S>,
}

#[derive(Debug)]
pub struct NatsMessageHeader {
    pub target: ServiceKind,
    pub sender: SenderId,
    pub recipient: RecipientId,
    pub msg_type: NatsMessageType,
}

// ============================================================
// Конструкторы (отправка) — доступны для любого состояния
// ============================================================

// impl<T: EnvelopePayload> NatsMessage<T, Core> {
//     #[inline]
//     pub fn new_command(
//         target: ServiceKind,
//         sender: SenderId,
//         recipient: RecipientId,
//         envelope: Envelope<T>,
//     ) -> Result<Self, crate::Error> {
//         let data = Bytes::from(lib_protocol::encode(&envelope)?);
//         Ok(Self {
//             target,
//             sender,
//             recipient,
//             msg_type: NatsMessageType::Command,
//             message: Message { envelope, data },
//             js_msg: None,
//             _state: PhantomData,
//         })
//     }

//     #[inline]
//     pub fn new_event(
//         target: ServiceKind,
//         sender: SenderId,
//         recipient: RecipientId,
//         envelope: Envelope<T>,
//     ) -> Result<Self, crate::Error> {
//         let data = Bytes::from(lib_protocol::encode(&envelope)?);
//         Ok(Self {
//             target,
//             sender,
//             recipient,
//             msg_type: NatsMessageType::Event,
//             message: Message { envelope, data },
//             js_msg: None,
//             _state: PhantomData,
//         })
//     }
// }

// impl<T: EnvelopePayload> NatsMessage<T, JetStream> {
//     #[inline]
//     pub fn new_command_js(
//         target: ServiceKind,
//         sender: SenderId,
//         recipient: RecipientId,
//         envelope: Envelope<T>,
//     ) -> Result<Self, crate::Error> {
//         let data = Bytes::from(lib_protocol::encode(&envelope)?);
//         Ok(Self {
//             target,
//             sender,
//             recipient,
//             msg_type: NatsMessageType::Command,
//             message: Message { envelope, data },
//             js_msg: None,
//             _state: PhantomData,
//         })
//     }

//     #[inline]
//     pub fn new_event_js(
//         target: ServiceKind,
//         sender: SenderId,
//         recipient: RecipientId,
//         envelope: Envelope<T>,
//     ) -> Result<Self, crate::Error> {
//         let data = Bytes::from(lib_protocol::encode(&envelope)?);
//         Ok(Self {
//             target,
//             sender,
//             recipient,
//             msg_type: NatsMessageType::Event,
//             message: Message { envelope, data },
//             js_msg: None,
//             _state: PhantomData,
//         })
//     }
// }

impl<S: MessageState, T: EnvelopePayload> NatsMessage<T, S> {
    #[inline]
    pub fn new_command(
        target: ServiceKind,
        sender: SenderId,
        recipient: RecipientId,
        envelope: Envelope<T>,
    ) -> Result<Self, crate::Error> {
        let data = Bytes::from(lib_protocol::encode(&envelope)?);
        Ok(Self {
            target,
            sender,
            recipient,
            msg_type: NatsMessageType::Command,
            message: Message { envelope, data },
            js_msg: None,
            _state: PhantomData,
        })
    }

    #[inline]
    pub fn new_event(
        target: ServiceKind,
        sender: SenderId,
        recipient: RecipientId,
        envelope: Envelope<T>,
    ) -> Result<Self, crate::Error> {
        let data = Bytes::from(lib_protocol::encode(&envelope)?);
        Ok(Self {
            target,
            sender,
            recipient,
            msg_type: NatsMessageType::Event,
            message: Message { envelope, data },
            js_msg: None,
            _state: PhantomData,
        })
    }
}

// ============================================================
// Парсинг (приём) — header-only, lazy decode
// ============================================================

impl<S: MessageState> NatsMessage<Bytes, S> {
    /// Создать из Core NATS сообщения
    #[inline(always)]
    pub fn from_core(msg: async_nats::Message) -> Result<Self, NatsHeaderError> {
        Self::from_bytes(msg.payload)
    }

    /// Парсинг: NATS-заголовок + Envelope-заголовок. Payload НЕ трогаем.
    pub fn from_bytes(data: Bytes) -> Result<Self, NatsHeaderError> {
        let (header, header_size) = Self::peek_header(&data)?;
        let payload = unpack_bin_payload(data.slice(header_size..))?;

        let message = Message::from_raw_bytes(payload)
            .map_err(|e| NatsHeaderError::InvalidEnvelopeHeader(e.to_string()))?;

        Ok(Self {
            target: header.target,
            sender: header.sender,
            recipient: header.recipient,
            msg_type: header.msg_type,
            message,
            js_msg: None,
            _state: PhantomData,
        })
    }

    /// Полная десериализация payload'а по типу.
    ///
    /// `Bytes` разделяются (zero-copy), лишних аллокаций нет.
    pub fn decode<T: EnvelopePayload>(self) -> Result<NatsMessage<T, S>, crate::Error> {
        let message = Message::from_bytes(self.message.data)?;

        Ok(NatsMessage {
            target: self.target,
            sender: self.sender,
            recipient: self.recipient,
            msg_type: self.msg_type,
            message,
            js_msg: self.js_msg,
            _state: PhantomData,
        })
    }
}

// ============================================================
// JetStream-часть
// ============================================================

impl NatsMessage<Bytes, JetStream> {
    pub async fn from_jetstream(
        _ctx: async_nats::jetstream::Context,
        _stream_name: String,
        _consumer_name: String,
        msg: async_nats::jetstream::Message,
    ) -> Result<Self, NatsHeaderError> {
        let mut nats_msg = Self::from_bytes(msg.payload.clone())?;
        nats_msg.js_msg = Some(msg);
        Ok(nats_msg)
    }
}

impl<T> NatsMessage<T, JetStream> {
    pub async fn ack(&self) -> Result<(), crate::Error> {
        if let Some(msg) = &self.js_msg {
            msg.ack()
                .await
                .map_err(|e| crate::Error::JetStreamAckFailed(e.to_string()))?;
        }
        Ok(())
    }

    pub fn into_core(self) -> NatsMessage<T, Core> {
        NatsMessage {
            target: self.target,
            sender: self.sender,
            recipient: self.recipient,
            msg_type: self.msg_type,
            message: self.message,
            js_msg: None,
            _state: PhantomData,
        }
    }

    pub async fn into_core_acked(self) -> Result<NatsMessage<T, Core>, crate::Error> {
        self.ack().await?;
        Ok(self.into_core())
    }
}

// ============================================================
// Общие accessor'ы
// ============================================================

impl<T, S: MessageState> NatsMessage<T, S> {
    #[inline(always)]
    pub fn envelope(&self) -> &Envelope<T> {
        &self.message.envelope
    }

    #[inline(always)]
    pub fn payload(&self) -> &T {
        &self.message.envelope.payload
    }

    #[inline(always)]
    pub fn kind(&self) -> lib_protocol::envelope::EnvelopeKind {
        self.message.envelope.kind
    }

    #[inline(always)]
    pub fn request_id(&self) -> lib_protocol::identifiers::RequestId {
        self.message.envelope.request_id
    }

    #[inline(always)]
    pub fn as_bytes(&self) -> &Bytes {
        &self.message.data
    }

    pub fn into_bytes(self) -> Bytes {
        self.message.data
    }

    #[inline(always)]
    pub const fn is_command(&self) -> bool {
        matches!(self.msg_type, NatsMessageType::Command)
    }

    #[inline(always)]
    pub const fn is_event(&self) -> bool {
        matches!(self.msg_type, NatsMessageType::Event)
    }

    /// Роутинг по сервису и kind БЕЗ декодирования payload'а.
    #[inline(always)]
    pub fn matches(
        &self,
        service: ServiceKind,
        kind: lib_protocol::envelope::EnvelopeKind,
    ) -> bool {
        self.target == service && self.message.envelope.kind == kind
    }
}

// ============================================================
// Парсинг заголовка без создания NatsMessage
// ============================================================

impl<T, S: MessageState> NatsMessage<T, S> {
    /// Парсинг NATS-заголовка без создания NatsMessage.
    #[inline]
    pub fn peek_header(bytes: &[u8]) -> Result<(NatsMessageHeader, usize), NatsHeaderError> {
        let mut offset = 0;

        // array header (для NatsMessage это всегда 0x95 = fixarray(5))
        match bytes[offset] {
            0x90..=0x9f => offset += 1,
            0xdc => {
                if offset + 3 > bytes.len() {
                    return Err(NatsHeaderError::InsufficientBytes("array16"));
                }
                offset += 3;
            }
            0xdd => {
                if offset + 5 > bytes.len() {
                    return Err(NatsHeaderError::InsufficientBytes("array32"));
                }
                offset += 5;
            }
            b => return Err(NatsHeaderError::InvalidArrayHeader(b)),
        }

        // target
        let (target_u16, consumed) = parse_u16(&bytes[offset..])?;
        offset += consumed;
        let target = ServiceKind::new(target_u16);

        // sender
        let (sender, consumed) = parse_sender(&bytes[offset..])?;
        offset += consumed;

        // recipient
        let (recipient, consumed) = parse_recipient(&bytes[offset..])?;
        offset += consumed;

        // msg_type
        let (msg_type_byte, consumed) = parse_u8(&bytes[offset..])?;
        offset += consumed;
        let msg_type = match msg_type_byte {
            0 => NatsMessageType::Command,
            1 => NatsMessageType::Event,
            _ => return Err(NatsHeaderError::InvalidMessageType(msg_type_byte)),
        };

        Ok((
            NatsMessageHeader {
                target,
                sender,
                recipient,
                msg_type,
            },
            offset,
        ))
    }
}

/// Распаковывает MessagePack bin8/bin16/bin32 если payload обёрнут
#[inline]
fn unpack_bin_payload(payload: Bytes) -> Result<Bytes, NatsHeaderError> {
    match payload.first() {
        Some(&0xc4) => {
            // bin8
            if payload.len() < 2 {
                return Err(NatsHeaderError::InsufficientBytes("bin8"));
            }
            let len = payload[1] as usize;
            if payload.len() < 2 + len {
                return Err(NatsHeaderError::InsufficientBytes("bin8 data"));
            }
            Ok(payload.slice(2..2 + len))
        }
        Some(&0xc5) => {
            // bin16
            if payload.len() < 3 {
                return Err(NatsHeaderError::InsufficientBytes("bin16"));
            }
            let len = u16::from_be_bytes([payload[1], payload[2]]) as usize;
            if payload.len() < 3 + len {
                return Err(NatsHeaderError::InsufficientBytes("bin16 data"));
            }
            Ok(payload.slice(3..3 + len))
        }
        Some(&0xc6) => {
            // bin32
            if payload.len() < 5 {
                return Err(NatsHeaderError::InsufficientBytes("bin32"));
            }
            let len = u32::from_be_bytes([payload[1], payload[2], payload[3], payload[4]]) as usize;
            if payload.len() < 5 + len {
                return Err(NatsHeaderError::InsufficientBytes("bin32 data"));
            }
            Ok(payload.slice(5..5 + len))
        }
        _ => Ok(payload),
    }
}

// ==================== Парсеры ====================

#[inline(always)]
fn parse_u8(bytes: &[u8]) -> Result<(u8, usize), NatsHeaderError> {
    if bytes.is_empty() {
        return Err(NatsHeaderError::EmptyInteger);
    }

    match bytes[0] {
        0x00..=0x7f => Ok((bytes[0], 1)),
        0xcc => {
            if bytes.len() < 2 {
                return Err(NatsHeaderError::InsufficientBytes("uint8"));
            }
            Ok((bytes[1], 2))
        }
        b => Err(NatsHeaderError::InvalidIntegerFormat(b)),
    }
}

#[inline(always)]
fn parse_u16(bytes: &[u8]) -> Result<(u16, usize), NatsHeaderError> {
    if bytes.is_empty() {
        return Err(NatsHeaderError::EmptyInteger);
    }

    match bytes[0] {
        0x00..=0x7f => Ok((bytes[0] as u16, 1)),

        0xcc => {
            if bytes.len() < 2 {
                return Err(NatsHeaderError::InsufficientBytes("uint8"));
            }

            Ok((bytes[1] as u16, 2))
        }

        0xcd => {
            if bytes.len() < 3 {
                return Err(NatsHeaderError::InsufficientBytes("uint16"));
            }

            Ok((u16::from_be_bytes([bytes[1], bytes[2]]), 3))
        }

        b => Err(NatsHeaderError::InvalidIntegerFormat(b)),
    }
}

#[inline(always)]
fn parse_u64(bytes: &[u8]) -> Result<(u64, usize), NatsHeaderError> {
    if bytes.is_empty() {
        return Err(NatsHeaderError::EmptyInteger);
    }

    match bytes[0] {
        0x00..=0x7f => Ok((bytes[0] as u64, 1)),
        0xcc => {
            if bytes.len() < 2 {
                return Err(NatsHeaderError::InsufficientBytes("uint8"));
            }
            Ok((bytes[1] as u64, 2))
        }
        0xcd => {
            if bytes.len() < 3 {
                return Err(NatsHeaderError::InsufficientBytes("uint16"));
            }
            Ok((u16::from_be_bytes([bytes[1], bytes[2]]) as u64, 3))
        }
        0xce => {
            if bytes.len() < 5 {
                return Err(NatsHeaderError::InsufficientBytes("uint32"));
            }
            Ok((
                u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]) as u64,
                5,
            ))
        }
        0xcf => {
            if bytes.len() < 9 {
                return Err(NatsHeaderError::InsufficientBytes("uint64"));
            }
            Ok((
                u64::from_be_bytes([
                    bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8],
                ]),
                9,
            ))
        }
        b => Err(NatsHeaderError::InvalidIntegerFormat(b)),
    }
}

/// Парсит `SenderId`. Формат см. в комментарии к `impl Serialize for SenderId`.
#[inline]
fn parse_sender(bytes: &[u8]) -> Result<(SenderId, usize), NatsHeaderError> {
    if bytes.is_empty() {
        return Err(NatsHeaderError::EmptyInteger);
    }

    match bytes[0] {
        // SenderId::None
        0x00 => Ok((SenderId::None, 1)),

        // SenderId::System
        0x03 => Ok((SenderId::System, 1)),

        // SenderId::User / SenderId::Service — fixarray(2): [tag, payload]
        0x92 => {
            let (tag, consumed) = parse_u8(&bytes[1..])?;
            let mut offset = 1 + consumed;

            match tag {
                SENDER_TAG_USER => {
                    // bin8(16) UserId
                    if offset + 2 > bytes.len() {
                        return Err(NatsHeaderError::InsufficientBytes("sender UserId marker"));
                    }
                    if bytes[offset] != 0xc4 || bytes[offset + 1] != 0x10 {
                        return Err(NatsHeaderError::InvalidUuid(
                            "Expected bin8(16) for UserId".into(),
                        ));
                    }
                    offset += 2;

                    if offset + 16 > bytes.len() {
                        return Err(NatsHeaderError::InsufficientBytes("sender UserId"));
                    }
                    let mut uuid_bytes = [0u8; 16];
                    uuid_bytes.copy_from_slice(&bytes[offset..offset + 16]);
                    offset += 16;

                    Ok((SenderId::User(UserId::from_bytes(uuid_bytes)), offset))
                }
                SENDER_TAG_SERVICE => {
                    let (svc_u16, consumed) = parse_u16(&bytes[offset..])?;
                    offset += consumed;
                    let svc = ServiceKind::new(svc_u16);
                    Ok((SenderId::Service(svc), offset))
                }
                t => Err(NatsHeaderError::InvalidSenderTag(t)),
            }
        }

        b => Err(NatsHeaderError::InvalidIntegerFormat(b)),
    }
}

#[inline]
fn parse_recipient(bytes: &[u8]) -> Result<(RecipientId, usize), NatsHeaderError> {
    if bytes.is_empty() {
        return Err(NatsHeaderError::EmptyInteger);
    }

    match bytes[0] {
        // RecipientId::Broadcast
        0x00 => Ok((RecipientId::Broadcast, 1)),

        // ConnectionId — fixarray(3): [tag=0, user_id, session_id]
        0x93 => {
            let (typ, consumed) = parse_u8(&bytes[1..])?;
            let mut offset = 1 + consumed;
            if typ != 0 {
                return Err(NatsHeaderError::InvalidRecipientType(typ));
            }
            let (user_id, c1) = parse_uuid::<UserId>(bytes, offset)?;
            offset += c1;
            let (session_id, c2) = parse_uuid::<SessionId>(bytes, offset)?;
            offset += c2;
            Ok((
                RecipientId::ConnectionId(ConnectionId::from_parts(user_id, session_id)),
                offset,
            ))
        }

        // UserId / SessionId / StreamId — fixarray(2): [tag, id]
        0x92 => {
            let (typ, consumed) = parse_u8(&bytes[1..])?;
            let mut offset = 1 + consumed;
            match typ {
                1 => {
                    let (id, consumed) = parse_uuid::<UserId>(bytes, offset)?;
                    offset += consumed;
                    Ok((RecipientId::UserId(id), offset))
                }
                2 => {
                    let (id, consumed) = parse_uuid::<SessionId>(bytes, offset)?;
                    offset += consumed;
                    Ok((RecipientId::SessionId(id), offset))
                }
                3 => {
                    let (id, consumed) = parse_u64(&bytes[offset..])?;
                    offset += consumed;
                    Ok((RecipientId::StreamId(StreamId::new(id)), offset))
                }
                t => Err(NatsHeaderError::InvalidRecipientType(t)),
            }
        }

        b => Err(NatsHeaderError::InvalidIntegerFormat(b)),
    }
}

/// Парсит bin8(16) UUID по offset'у
#[inline(always)]
fn parse_uuid<T: From<uuid::Uuid>>(
    bytes: &[u8],
    offset: usize,
) -> Result<(T, usize), NatsHeaderError> {
    if offset + 2 > bytes.len() {
        return Err(NatsHeaderError::InsufficientBytes("uuid marker"));
    }
    if bytes[offset] != 0xc4 || bytes[offset + 1] != 0x10 {
        return Err(NatsHeaderError::InvalidUuid("Expected bin8(16)".into()));
    }
    let start = offset + 2;
    if start + 16 > bytes.len() {
        return Err(NatsHeaderError::InsufficientBytes("uuid data"));
    }
    let mut uuid_bytes = [0u8; 16];
    uuid_bytes.copy_from_slice(&bytes[start..start + 16]);
    Ok((T::from(uuid::Uuid::from_bytes(uuid_bytes)), 2 + 16))
}

// ==================== Сериализация ====================

/// Wire-формат не меняется: [target, sender, recipient, msg_type, payload(bin)].
impl<T, S: MessageState> Serialize for NatsMessage<T, S> {
    #[inline]
    fn serialize<Sr>(&self, serializer: Sr) -> Result<Sr::Ok, Sr::Error>
    where
        Sr: serde::Serializer,
    {
        use serde::ser::SerializeTuple;
        let mut seq = serializer.serialize_tuple(5)?;
        seq.serialize_element(&self.target.raw())?;
        seq.serialize_element(&self.sender)?;
        seq.serialize_element(&self.recipient)?;
        seq.serialize_element(&(self.msg_type as u8))?;
        seq.serialize_element(&self.message.data)?;
        seq.end()
    }
}

impl Serialize for RecipientId {
    #[inline]
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeTuple;
        match self {
            RecipientId::Broadcast => serializer.serialize_u8(0),
            RecipientId::ConnectionId(id) => {
                let mut seq = serializer.serialize_tuple(3)?;
                seq.serialize_element(&0u8)?;
                seq.serialize_element(&id.user_id())?;
                seq.serialize_element(&id.session_id())?;
                seq.end()
            }
            RecipientId::UserId(id) => {
                let mut seq = serializer.serialize_tuple(2)?;
                seq.serialize_element(&1u8)?;
                seq.serialize_element(id)?;
                seq.end()
            }
            RecipientId::SessionId(id) => {
                let mut seq = serializer.serialize_tuple(2)?;
                seq.serialize_element(&2u8)?;
                seq.serialize_element(id)?;
                seq.end()
            }
            RecipientId::StreamId(id) => {
                let mut seq = serializer.serialize_tuple(2)?;
                seq.serialize_element(&3u8)?;
                seq.serialize_element(&id.raw())?;
                seq.end()
            }
        }
    }
}

// ============================================================
// Тесты
// ============================================================

#[cfg(test)]
mod tests {
    use lib_protocol::{
        Envelope, encode,
        identifiers::{ChannelId, IdUuid},
    };
    use lib_utils::time::Instant;

    use crate::tests::{ChatCommand, ChatTarget};

    use super::*;

    const SERVICE: ServiceKind = ServiceKind::new(1);

    fn make_send_envelope() -> Envelope<ChatCommand> {
        Envelope::new(ChatCommand::Send {
            target: ChatTarget::Channel(ChannelId::from_u128(456)),
            content: Bytes::from_static(b"Hello, World!"),
            nonce: 42,
            reply_to: None,
        })
    }

    #[test]
    fn test_nats_message_roundtrip() {
        let sender = SenderId::User(UserId::from_u128(13));
        let user_id = UserId::from_u128(123);

        let nats_msg = NatsMessage::<_, Core>::new_command(
            SERVICE,
            sender,
            RecipientId::UserId(user_id),
            make_send_envelope(),
        )
        .unwrap();

        let bytes = encode(&nats_msg).unwrap();
        let received = NatsMessage::<Bytes>::from_bytes(Bytes::from(bytes)).unwrap();

        assert_eq!(received.sender, sender);
        assert_eq!(received.target, SERVICE);
        assert_eq!(received.recipient, RecipientId::UserId(user_id));
        assert!(received.is_command());
        assert!(received.kind().is_command());
    }

    #[test]
    fn test_nats_message_lazy_decode() {
        let sender = SenderId::User(UserId::from_u128(13));
        let user_id = UserId::from_u128(123);

        let nats_msg = NatsMessage::<_, Core>::new_command(
            SERVICE,
            sender,
            RecipientId::UserId(user_id),
            make_send_envelope(),
        )
        .unwrap();

        let bytes = encode(&nats_msg).unwrap();

        // Роутинг до decode — только заголовки
        let received = NatsMessage::<Bytes>::from_bytes(Bytes::from(bytes)).unwrap();
        assert_eq!(received.target, SERVICE);
        assert!(received.kind().is_command());

        // Ленивый decode
        let typed = received.decode::<ChatCommand>().unwrap();
        match typed.payload() {
            ChatCommand::Send { content, .. } => {
                assert_eq!(content, "Hello, World!");
            }
            _ => panic!("Wrong payload"),
        }
    }

    #[test]
    fn test_nats_message_size() {
        let sender = SenderId::User(UserId::from_u128(13));
        let user_id = UserId::from_u128(123);

        let envelope = make_send_envelope();
        let envelope_bytes_len = lib_protocol::encode(&envelope).unwrap().len();

        let nats_msg = NatsMessage::<_, Core>::new_command(
            SERVICE,
            sender,
            RecipientId::UserId(user_id),
            envelope,
        )
        .unwrap();

        let bytes = encode(&nats_msg).unwrap();
        println!("NatsMessage size: {} bytes", bytes.len());
        println!("Envelope size: {} bytes", envelope_bytes_len);
        println!("Overhead: {} bytes", bytes.len() - envelope_bytes_len);

        assert!(bytes.len() - envelope_bytes_len < 50);
    }

    #[test]
    fn test_nats_message_parse_speed() {
        let sender = SenderId::User(UserId::from_u128(13));
        let user_id = UserId::from_u128(123);

        let nats_msg = NatsMessage::<_, Core>::new_command(
            SERVICE,
            sender,
            RecipientId::UserId(user_id),
            make_send_envelope(),
        )
        .unwrap();

        let bytes = encode(&nats_msg).unwrap();
        let bytes = Bytes::from(bytes);

        println!("\n📊 ТЕСТ СКОРОСТИ ПАРСИНГА NATS MESSAGE");
        println!("────────────────────────────────");
        println!("Размер сообщения: {} байт", bytes.len());
        println!("────────────────────────────────");

        const ITERATIONS: u32 = 100_000;

        // Только NATS-заголовок
        let start = Instant::now();
        for _ in 0..ITERATIONS {
            let (header, _offset) = NatsMessage::<Bytes>::peek_header(&bytes).unwrap();
            assert_eq!(header.target, SERVICE);
            assert_eq!(header.recipient, RecipientId::UserId(user_id));
            assert_eq!(header.msg_type, NatsMessageType::Command);
        }
        let header_per_op = start.elapsed() / ITERATIONS;
        println!(
            "🔍 ТОЛЬКО NATS-ЗАГОЛОВОК: {:?} ({} ns)",
            header_per_op,
            header_per_op.as_nanos()
        );

        // NATS-заголовок + Envelope-заголовок (from_bytes)
        let start = Instant::now();

        for _ in 0..ITERATIONS {
            let msg = NatsMessage::<Bytes>::from_bytes(bytes.clone()).unwrap();
            assert_eq!(msg.target, SERVICE);
            assert_eq!(msg.sender, sender);
            assert!(msg.kind().is_command());
        }
        let from_bytes_per_op = start.elapsed() / ITERATIONS;
        println!(
            "📦 ОБА ЗАГОЛОВКА (from_bytes): {:?} ({} ns)",
            from_bytes_per_op,
            from_bytes_per_op.as_nanos()
        );

        println!(
            "📈 from_bytes медленнее peek_header в {:.1}x",
            from_bytes_per_op.as_nanos() as f64 / header_per_op.as_nanos() as f64
        );
    }

    #[test]
    fn test_recipient_connection_id_roundtrip() {
        let user_id = UserId::from_u128(123);
        let session_id = SessionId::now_v7();
        let cid = ConnectionId::from_parts(user_id, session_id);

        let msg = NatsMessage::<_, Core>::new_command(
            SERVICE,
            SenderId::None,
            RecipientId::ConnectionId(cid),
            make_send_envelope(),
        )
        .unwrap();

        let bytes = encode(&msg).unwrap();
        let received = NatsMessage::<Bytes>::from_bytes(Bytes::from(bytes)).unwrap();

        assert_eq!(received.recipient, RecipientId::ConnectionId(cid));
        assert_eq!(received.recipient.user_id(), Some(user_id));
    }
}
