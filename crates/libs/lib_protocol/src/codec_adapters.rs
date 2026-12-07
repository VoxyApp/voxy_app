//! Адаптеры `lib_codec` для протокольных типов, определённых вне `lib_codec`.

use bytes::Bytes;
use lib_codec::{FieldCodec, Measured, Reader, WireDecode, WireEncode, WireError, WireErrorKind, WireResult, Writer};
use lib_utils::time::Timestamp;

use crate::types::Utf8Bytes;

/// `Utf8Bytes` ↔ `bin` (как у текущего serde-пути), UTF-8 проверяется один раз.
impl WireEncode for Utf8Bytes {
    #[inline]
    fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
        w.write_bin(self.as_bytes());
        Ok(())
    }
}

impl WireDecode for Utf8Bytes {
    #[inline]
    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
        let at = r.position();
        let bin: Bytes = r.read_bin()?;
        Utf8Bytes::try_from(bin).map_err(|_| WireError::new(WireErrorKind::InvalidUtf8, at))
    }
}

impl Measured for Utf8Bytes {
    #[inline]
    fn measured_len(&self) -> usize {
        self.as_bytes().len()
    }
}

/// `Timestamp` ↔ i64 микросекунды с Unix epoch (как текущий serde-путь).
/// Использование: `#[messagepack(with = TimestampMicros)]`.
pub struct TimestampMicros;

impl FieldCodec<Timestamp> for TimestampMicros {
    #[inline]
    fn encode(value: &Timestamp, w: &mut Writer) -> WireResult<()> {
        w.write_i64(value.as_micros_i64());
        Ok(())
    }

    #[inline]

    fn decode(r: &mut Reader<'_>) -> WireResult<Timestamp> {
        let at = r.position();
        let micros: i64 = r.read_i64()?;
        let micros = u64::try_from(micros).map_err(|_| WireError::new(WireErrorKind::OutOfRange, at))?;
        Ok(Timestamp::from_micros(micros))
    }
}

#[cfg(feature = "envelope")]
mod envelope_kinds {
    use super::*;
    use crate::envelope::{EnvelopeKind, ServiceKind};

    impl WireEncode for ServiceKind {
        #[inline]
        fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
            w.write_u64(u64::from(self.raw()));
            Ok(())
        }
    }

    impl WireDecode for ServiceKind {
        #[inline]
        fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
            r.read_uint::<u16>().map(ServiceKind::new)
        }
    }

    impl WireEncode for EnvelopeKind {
        #[inline]
        fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
            if self.raw() > EnvelopeKind::VALID_MAX {
                return Err(WireError::new(WireErrorKind::OutOfRange, w.len()));
            }
            w.write_u64(u64::from(self.raw()));
            Ok(())
        }
    }

    /// Диапазон команд/событий проверяется при чтении, как в ручном парсере.
    impl WireDecode for EnvelopeKind {
        #[inline]
        fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
            let at = r.position();
            let raw = r.read_uint::<u16>()?;
            if raw > EnvelopeKind::VALID_MAX {
                return Err(WireError::new(WireErrorKind::OutOfRange, at));
            }
            Ok(EnvelopeKind(raw))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Типы из других крейтов и типы с ручной сериализацией. Форматы — ровно как у текущего serde-пути.
// ---------------------------------------------------------------------------------------------

/// `Uuid` как bin ровно из 16 байт (так serde пишет `Uuid` в бинарных форматах).
pub struct UuidBin;

impl FieldCodec<uuid::Uuid> for UuidBin {
    #[inline]
    fn encode(value: &uuid::Uuid, w: &mut Writer) -> WireResult<()> {
        w.write_bin(value.as_bytes());
        Ok(())
    }

    #[inline]
    fn decode(r: &mut Reader<'_>) -> WireResult<uuid::Uuid> {
        let at = r.position();
        let bin = r.read_bin_ref()?;
        let raw: [u8; 16] = bin.try_into().map_err(|_| {
            WireError::new(WireErrorKind::LengthMismatch { expected: 16, found: bin.len() }, at)
        })?;
        Ok(uuid::Uuid::from_bytes(raw))
    }
}

/// `Secret32` как bin из 32 байт. Секрет не форматируется и не копируется лишний раз.
pub struct Secret32Codec;

impl FieldCodec<lib_crypto::secret::Secret32> for Secret32Codec {
    fn encode(value: &lib_crypto::secret::Secret32, w: &mut Writer) -> WireResult<()> {
        w.write_bin(value.as_ref());
        Ok(())
    }

    fn decode(r: &mut Reader<'_>) -> WireResult<lib_crypto::secret::Secret32> {
        let at = r.position();
        let bin = r.read_bin_ref()?;
        lib_crypto::secret::Secret32::from_slice(bin)
            .map_err(|_| WireError::new(WireErrorKind::LengthMismatch { expected: 32, found: bin.len() }, at))
    }
}

/// `PermMask` как 16 байт little-endian в bin.
impl WireEncode for crate::perm_mask::PermMask {
    #[inline]
    fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
        w.write_bin(&self.to_bytes());
        Ok(())
    }
}

impl WireDecode for crate::perm_mask::PermMask {
    #[inline]
    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
        let at = r.position();
        let bin = r.read_bin_ref()?;
        let raw: [u8; 16] = bin.try_into().map_err(|_| {
            WireError::new(WireErrorKind::LengthMismatch { expected: 16, found: bin.len() }, at)
        })?;
        Ok(Self::from_bytes(raw))
    }
}

/// `StreamId` как u64 с проверкой через `TryFrom<u64>` (как `serde(try_from = "u64")`).
impl WireEncode for crate::identifiers::StreamId {
    #[inline]
    fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
        w.write_u64(u64::from(*self));
        Ok(())
    }
}

impl WireDecode for crate::identifiers::StreamId {
    #[inline]
    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
        let at = r.position();
        let raw = r.read_u64()?;
        Self::try_from(raw).map_err(|_| WireError::new(WireErrorKind::Custom("invalid stream id"), at))
    }
}

/// `chrono::DateTime<Utc>` как строка RFC 3339 (так serde пишет его в не-human-readable формате).
pub struct Rfc3339Utc;

impl FieldCodec<chrono::DateTime<chrono::Utc>> for Rfc3339Utc {
    fn encode(value: &chrono::DateTime<chrono::Utc>, w: &mut Writer) -> WireResult<()> {
        w.write_str(&value.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true));
        Ok(())
    }

    fn decode(r: &mut Reader<'_>) -> WireResult<chrono::DateTime<chrono::Utc>> {
        let at = r.position();
        let s = r.read_str_ref()?;
        chrono::DateTime::parse_from_rfc3339(s)
            .map(|d| d.with_timezone(&chrono::Utc))
            .map_err(|_| WireError::new(WireErrorKind::Custom("invalid RFC 3339 timestamp"), at))
    }
}
