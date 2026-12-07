//! Схема конверта для `lib_codec`: один источник и проекции поверх него.
//!
//! `WireEnvelope<T>` описывает раскладку целиком; `WireHeader` / `WireRoute` —
//! декодирующие проекции той же схемы, `WireEnvelopeBytes` — полный вид с raw-payload.
//! Раскладка байт совпадает с текущей (`Envelope` через serde и `EnvelopeHeader::from_bytes`).

use lib_codec::MessagePack;
use lib_utils::time::Timestamp;

use super::{kind::EnvelopeKind, ServiceKind};
use crate::{codec_adapters::TimestampMicros, identifiers::RequestId};

#[derive(Debug, Clone, MessagePack)]
#[messagepack(name = "envelope", version = 1)]
pub struct WireEnvelope<T> {
    pub request_id: RequestId,
    #[messagepack(with = TimestampMicros)]
    pub timestamp: Timestamp,
    pub version: u16,
    pub service: ServiceKind,
    pub kind: EnvelopeKind,
    #[messagepack(payload(service = service, kind = kind))]
    pub payload: T,
}

/// Префиксная проекция: пять полей до payload.
#[derive(Debug, Clone, Copy, MessagePack)]
#[messagepack(of = WireEnvelope)]
pub struct WireHeader {
    pub request_id: RequestId,
    pub timestamp: Timestamp,
    pub version: u16,
    pub service: ServiceKind,
    pub kind: EnvelopeKind,
}

/// Разреженная проекция для роутинга.
#[derive(Debug, Clone, Copy, MessagePack)]
#[messagepack(of = WireEnvelope)]
pub struct WireRoute {
    pub kind: EnvelopeKind,
    pub request_id: RequestId,
}

/// Полный вид: payload — закодированное MessagePack-значение, делящее буфер кадра.
#[derive(Debug, Clone, MessagePack)]
#[messagepack(of = WireEnvelope)]
pub struct WireEnvelopeBytes {
    pub request_id: RequestId,
    pub timestamp: Timestamp,
    pub version: u16,
    pub service: ServiceKind,
    pub kind: EnvelopeKind,
    #[messagepack(raw)]
    pub payload: bytes::Bytes,
}

/// Payload, чей вариант известен ключом заголовка, а тело — обычная модель `B`.
/// Удобен там, где тип payload не enum из `define_service_*` (тесты, одиночные типы).
#[derive(Debug, Clone, PartialEq)]
pub struct Keyed<B> {
    pub key: (ServiceKind, EnvelopeKind),
    pub body: B,
}

impl<B: lib_codec::WireEncode + lib_codec::WireDecode> lib_codec::Dispatch<(ServiceKind, EnvelopeKind)> for Keyed<B> {
    fn key(&self) -> (ServiceKind, EnvelopeKind) {
        self.key
    }

    fn encode_body(&self, w: &mut lib_codec::Writer) -> lib_codec::WireResult<()> {
        self.body.encode_wire(w)
    }

    fn decode_body(key: (ServiceKind, EnvelopeKind), r: &mut lib_codec::Reader<'_>) -> lib_codec::WireResult<Self> {
        Ok(Self { key, body: B::decode_wire(r)? })
    }
}
