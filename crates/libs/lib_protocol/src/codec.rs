//! Кодек для MessagePack с поддержкой streaming

use bytes::{BufMut, Bytes, BytesMut};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[doc(hidden)]
pub mod rmp_serde {
    pub use rmp_serde::*;
}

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
// БАЗОВЫЕ ФУНКЦИИ
// =============================================================================

/// Кодирует значение в `Bytes` (без префикса длины)
pub fn to_bytes<T: Serialize>(value: &T) -> Result<Bytes> {
    Ok(Bytes::from(encode(value)?))
}

/// Декодирует значение из `Bytes` (без префикса длины)
pub fn from_bytes<T>(bytes: &Bytes) -> Result<T>
where
    T: for<'a> Deserialize<'a>,
{
    decode(bytes)
}

/// Кодирование в `Vec<u8>` без длины
pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    rmp_serde::to_vec(value).map_err(CodecError::from)
}

/// Декодирование из среза байт без длины
pub fn decode<T>(bytes: &[u8]) -> Result<T>
where
    T: for<'a> Deserialize<'a>,
{
    rmp_serde::from_slice(bytes).map_err(CodecError::from)
}

/// Кодирование в именованный формат (MAP)
#[doc(hidden)]
pub fn encode_named<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    rmp_serde::to_vec_named(value).map_err(CodecError::from)
}

// =============================================================================
// ЭНКОДЕР С ПЕРЕИСПОЛЬЗУЕМЫМ БУФЕРОМ
// =============================================================================

/// Энкодер с переиспользуемым буфером
pub struct Encoder {
    buf: BytesMut,
    initial_capacity: usize,
}

impl Encoder {
    pub const HEADER_SIZE: usize = 4;
    pub const DEFAULT_CAPACITY: usize = 1024;

    pub fn new() -> Self {
        Self::with_capacity(Self::DEFAULT_CAPACITY)
    }

    /// `capacity` — это ожидаемый размер полезной нагрузки (payload).
    /// Буфер выделяется с запасом под заголовок длины (`+ 4`).
    pub fn with_capacity(capacity: usize) -> Self {
        let total_capacity = capacity + Self::HEADER_SIZE;

        Self {
            buf: BytesMut::with_capacity(total_capacity),
            initial_capacity: total_capacity,
        }
    }

    /// Кодирует значение напрямую в буфер энкодера.
    /// Возвращает срез с сериализованными данными (zero-copy).
    pub fn encode<T: Serialize>(&mut self, value: &T) -> Result<&[u8]> {
        self.buf.clear();

        let mut serializer = rmp_serde::Serializer::new((&mut self.buf).writer());
        value.serialize(&mut serializer).map_err(CodecError::from)?;

        Ok(&self.buf[..])
    }

    /// Кодирует значение с 4-байтным префиксом длины: `[4 bytes u32 BE][payload]`.
    /// Позволяет передать фрейм в сокет одним вызовом `write_all`.
    pub fn encode_length_delimited<T: Serialize>(&mut self, value: &T) -> Result<&[u8]> {
        self.buf.clear();

        // Резервируем 4 байта под длину
        self.buf.put_u32(0);

        let mut serializer = rmp_serde::Serializer::new((&mut self.buf).writer());
        value.serialize(&mut serializer).map_err(CodecError::from)?;

        let payload_len = (self.buf.len() - Self::HEADER_SIZE) as u32;
        self.buf[0..Self::HEADER_SIZE].copy_from_slice(&payload_len.to_be_bytes());

        Ok(&self.buf[..])
    }

    /// Кодирует значение и возвращает независимый `Bytes`.
    ///
    /// Zero-copy: данные не копируются, `Bytes` забирает существующую аллокацию.
    /// Взамен аллоцируется новая capacity для `self.buf`, чтобы следующий
    /// `encode` не аллоцировал заново.
    pub fn encode_to_bytes<T: Serialize>(&mut self, value: &T) -> Result<Bytes> {
        self.encode(value)?;
        Ok(self.take().freeze())
    }

    /// Забирает накопленный буфер, сохраняя базовую емкость для будущих вызовов.
    pub fn take(&mut self) -> BytesMut {
        let taken = self.buf.split();
        self.buf.reserve(self.initial_capacity);
        taken
    }

    /// Текущая вместимость буфера
    pub fn capacity(&self) -> usize {
        self.buf.capacity()
    }
}

impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
// ДЕКОДЕР
// =============================================================================

#[derive(Default)]
pub struct Decoder;

impl Decoder {
    pub fn new() -> Self {
        Self
    }

    /// Декодирует из слайса байт (без префикса длины)
    pub fn decode<T>(&self, bytes: &[u8]) -> Result<T>
    where
        T: for<'a> Deserialize<'a>,
    {
        rmp_serde::from_slice(bytes).map_err(CodecError::from)
    }

    /// Декодирует из `Bytes` (без префикса длины)
    pub fn decode_from_bytes<T>(&self, bytes: &Bytes) -> Result<T>
    where
        T: for<'a> Deserialize<'a>,
    {
        self.decode(bytes.as_ref())
    }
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
        let bytes = encode(&original).unwrap();
        let decoded: String = decode(&bytes).unwrap();
        assert_eq!(original, decoded);
    }

    #[test]
    fn test_encoder() {
        let mut encoder = Encoder::new();
        let original = "Hello".to_string();

        let encoded = encoder.encode(&original).unwrap();
        let decoded: String = decode(encoded).unwrap();
        assert_eq!(original, decoded);
    }

    #[test]
    fn test_encoder_length_delimited() {
        let mut encoder = Encoder::new();
        let original = "Hello, Stream!".to_string();

        let framed = encoder.encode_length_delimited(&original).unwrap();
        assert!(framed.len() >= 4);

        let len = u32::from_be_bytes([framed[0], framed[1], framed[2], framed[3]]) as usize;
        assert_eq!(len, framed.len() - 4);

        let decoded: String = decode(&framed[4..]).unwrap();
        assert_eq!(original, decoded);
    }

    #[test]
    fn test_encoder_reuse_capacity() {
        let mut encoder = Encoder::with_capacity(256);
        let initial_cap = encoder.capacity();

        for i in 0..100 {
            let original = format!("Message {}", i);
            let bytes = encoder.encode_to_bytes(&original).unwrap();
            let decoded: String = decode(&bytes).unwrap();
            assert_eq!(original, decoded);

            // Проверяем, что capacity не обнулился в 0 после конвертации в Bytes
            assert!(encoder.capacity() >= initial_cap);
        }
    }

    #[test]
    fn test_encoder_take_preserves_capacity() {
        let mut encoder = Encoder::with_capacity(512);
        let _ = encoder.encode(&"test data").unwrap();

        let taken = encoder.take();
        assert!(!taken.is_empty());
        assert!(encoder.capacity() >= 512);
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
