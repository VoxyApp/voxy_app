//! Кодек для MessagePack с поддержкой streaming

use bytes::{Buf, BufMut, Bytes, BytesMut};
use serde::{Deserialize, Serialize};
use std::io::Write;

#[doc(hidden)]
pub mod rmp_serde {
    pub use rmp_serde::*;
}

pub fn to_bytes<T: Serialize>(value: &T) -> Result<Bytes> {
    Ok(Bytes::from(encode(value)?))
}

/// Декодирование из Bytes (с префиксом длины)
pub fn from_bytes<T>(bytes: Bytes) -> Result<T>
where
    T: for<'a> Deserialize<'a>,
{
    decode(&bytes)
}

/// Внутреннее кодирование без длины
pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    rmp_serde::to_vec(value).map_err(CodecError::from)
}

/// Внутреннее декодирование без длины
pub fn decode<T>(bytes: &[u8]) -> Result<T>
where
    T: for<'a> Deserialize<'a>,
{
    rmp_serde::from_slice(bytes).map_err(CodecError::from)
}

/// Кодирование в именованный формат (MAP) - для совместимости
/// ВНИМАНИЕ: используйте только если нужна совместимость с другими системами
#[doc(hidden)]
pub fn encode_named<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    rmp_serde::to_vec_named(value).map_err(CodecError::from)
}

// =============================================================================
// ЭНКОДЕР С ПЕРЕИСПОЛЬЗУЕМЫМ БУФЕРОМ
// =============================================================================

/// Энкодер с переиспользуемым буфером (без аллокаций!)
pub struct Encoder {
    buf: BytesMut,
}

impl Encoder {
    pub fn new() -> Self {
        Self {
            buf: BytesMut::with_capacity(1024),
        }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buf: BytesMut::with_capacity(capacity),
        }
    }

    pub fn encode<T: Serialize>(&mut self, value: &T) -> Result<&[u8]> {
        self.buf.clear();

        let mut writer = (&mut self.buf).writer();
        let mut serializer = rmp_serde::Serializer::new(&mut writer);

        value.serialize(&mut serializer).map_err(CodecError::from)?;

        writer
            .flush()
            .map_err(|_| CodecError::Protocol("Failed to flush".into()))?;

        Ok(&self.buf[..])
    }

    /// Кодирует без длины и возвращает Bytes (владеет данными)
    pub fn encode_to_bytes<T: Serialize>(&mut self, value: &T) -> Result<Bytes> {
        self.encode(value)?;
        Ok(self.buf.split().freeze())
    }

    pub fn take(&mut self) -> BytesMut {
        self.buf.split()
    }
}

impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
// ПРОСТОЙ ДЕКОДЕР (ДЛЯ ТЕСТОВ)
// =============================================================================

/// Простой декодер
pub struct Decoder {
    buf: BytesMut,
}

impl Decoder {
    pub fn new() -> Self {
        Self {
            buf: BytesMut::with_capacity(1024),
        }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buf: BytesMut::with_capacity(capacity),
        }
    }

    /// Декодирует из слайса байт (без префикса длины)
    pub fn decode<T>(&mut self, bytes: &[u8]) -> Result<T>
    where
        T: for<'a> Deserialize<'a>,
    {
        rmp_serde::from_slice(bytes).map_err(CodecError::from)
    }

    /// Декодирует из Bytes (без префикса длины)
    pub fn decode_from_bytes<T>(&mut self, bytes: Bytes) -> Result<T>
    where
        T: for<'a> Deserialize<'a>,
    {
        self.decode(&bytes)
    }

    /// Очищает внутренний буфер
    pub fn clear(&mut self) {
        self.buf.clear();
    }
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

// Error

use thiserror::Error;

pub type Result<T> = core::result::Result<T, CodecError>;

#[derive(Error, Debug)]
pub enum CodecError {
    #[error("Protocol error: {0}")]
    Protocol(String),

    #[error("Serialization error: {0}")]
    Serialization(#[from] rmp_serde::encode::Error),

    #[error("Deserialization error: {0}")]
    Deserialization(#[from] rmp_serde::decode::Error),

    #[error("Incomplete data: need {0} bytes, have {1}")]
    Incomplete(usize, usize),
}

// =============================================================================
// ТЕСТЫ
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_encode_decode() {
        let original = "Hello, World!".to_string();
        let bytes = encode(&original).unwrap(); // теперь с длиной
        let decoded: String = decode(&bytes).unwrap();
        assert_eq!(original, decoded);
    }

    #[test]
    fn test_encoder() {
        let mut encoder = Encoder::new();
        let original = "Hello".to_string();

        let encoded = encoder.encode(&original).unwrap(); // с длиной
        let decoded: String = decode(&encoded).unwrap();
        assert_eq!(original, decoded);
    }

    #[test]
    fn test_encoder_raw() {
        let mut encoder = Encoder::new();
        let original = "Hello".to_string();

        let encoded = encoder.encode(&original).unwrap();
        let decoded: String = decode(encoded).unwrap();
        assert_eq!(original, decoded);
    }

    #[test]
    fn test_encoder_reuse() {
        let mut encoder = Encoder::new();

        for i in 0..100 {
            let original = format!("Message {}", i);
            let encoded = encoder.encode(&original).unwrap();
            let decoded: String = decode(&encoded).unwrap();
            assert_eq!(original, decoded);
        }
    }

    #[test]
    fn test_struct_encode_decode() {
        #[derive(Debug, Serialize, Deserialize, PartialEq)]
        struct TestStruct {
            id: u32,
            name: String,
            active: bool,
        }

        let original = TestStruct {
            id: 42,
            name: "Test".to_string(),
            active: true,
        };

        let bytes = encode(&original).unwrap();
        let decoded: TestStruct = decode(&bytes).unwrap();
        assert_eq!(original, decoded);
    }
}
