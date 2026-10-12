use bytes::{Buf, Bytes};
use lib_protocol::identifiers::KeyId;
use serde::{Deserialize, Serialize, de::Visitor};
use std::fmt;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Header {
    pub version: Version,
    pub payload_type: PayloadType,
    pub algorithm: Algorithm,
    pub key_id: KeyId,
    pub flags: Flags,
}

impl Header {
    pub const SIZE: usize = 5;

    #[inline(always)]
    pub const fn as_bytes(&self) -> [u8; Self::SIZE] {
        [
            self.version as u8,
            self.payload_type as u8,
            self.algorithm as u8,
            self.key_id.0,
            self.flags.0,
        ]
    }

    #[inline(always)]
    pub const fn from_bytes(bytes: &[u8; Self::SIZE]) -> Option<Self> {
        let Some(version) = Version::from_u8(bytes[0]) else {
            return None;
        };
        let Some(payload_type) = PayloadType::from_u8(bytes[1]) else {
            return None;
        };
        let Some(algorithm) = Algorithm::from_u8(bytes[2]) else {
            return None;
        };

        Some(Self {
            version,
            payload_type,
            algorithm,
            key_id: KeyId(bytes[3]),
            flags: Flags(bytes[4]),
        })
    }

    /// Извлечь Header из среза байт
    pub const fn from_slice(slice: &[u8]) -> Option<Self> {
        if slice.len() < Self::SIZE {
            return None;
        }

        let Some(version) = Version::from_u8(slice[0]) else {
            return None;
        };
        let Some(payload_type) = PayloadType::from_u8(slice[1]) else {
            return None;
        };
        let Some(algorithm) = Algorithm::from_u8(slice[2]) else {
            return None;
        };

        Some(Self {
            version,
            payload_type,
            algorithm,
            key_id: KeyId(slice[3]),
            flags: Flags(slice[4]),
        })
    }

    /// Извлечь Header и вернуть остаток данных
    pub fn extract_remain(mut bytes: Bytes) -> Option<(Self, Bytes)> {
        if bytes.len() < Self::SIZE {
            return None;
        }

        let header = Self::from_slice(&bytes[..Self::SIZE])?;
        bytes.advance(Self::SIZE);
        Some((header, bytes))
    }
}

impl Serialize for Header {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        // Сериализуем как последовательность байт
        let bytes = [
            self.version as u8,
            self.payload_type as u8,
            self.algorithm as u8,
            self.key_id.0,
            self.flags.0,
        ];
        serializer.serialize_bytes(&bytes)
    }
}

// Кастомная десериализация
impl<'de> Deserialize<'de> for Header {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct HeaderVisitor;

        impl<'de> Visitor<'de> for HeaderVisitor {
            type Value = Header;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("5 bytes")
            }

            fn visit_bytes<E>(self, bytes: &[u8]) -> std::result::Result<Header, E>
            where
                E: serde::de::Error,
            {
                if bytes.len() != 5 {
                    return Err(E::invalid_length(bytes.len(), &self));
                }

                let version =
                    Version::from_u8(bytes[0]).ok_or_else(|| E::custom("Invalid version"))?;
                let payload_type = PayloadType::from_u8(bytes[1])
                    .ok_or_else(|| E::custom("Invalid token type"))?;
                let algorithm =
                    Algorithm::from_u8(bytes[2]).ok_or_else(|| E::custom("Invalid algorithm"))?;

                Ok(Header {
                    version,
                    payload_type,
                    algorithm,
                    key_id: KeyId(bytes[3]),
                    flags: Flags(bytes[4]),
                })
            }
        }

        deserializer.deserialize_bytes(HeaderVisitor)
    }
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flags(u8);

impl Flags {
    pub const fn none() -> Self {
        Self(0)
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum Algorithm {
    Ed25519 = 1,
}

impl Algorithm {
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::Ed25519),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum Version {
    V1 = 1,
}

impl Version {
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::V1),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum PayloadType {
    Access = 1,
    Refresh = 2,
    Id = 3,
    Csrf = 4,
    Tmp = 5,
}

impl PayloadType {
    #[inline(always)]
    #[cfg(test)]
    const fn all_types() -> [Self; 5] {
        [Self::Access, Self::Refresh, Self::Id, Self::Csrf, Self::Tmp]
    }

    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::Access),
            2 => Some(Self::Refresh),
            3 => Some(Self::Id),
            4 => Some(Self::Csrf),
            5 => Some(Self::Tmp),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;
    use lib_protocol::codec::{Encoder, decode, encode, from_bytes, to_bytes};

    // Вспомогательная функция для создания тестового header
    fn test_header() -> Header {
        Header {
            version: Version::V1,
            payload_type: PayloadType::Access,
            algorithm: Algorithm::Ed25519,
            key_id: KeyId(42),
            flags: Flags(0b10101010),
        }
    }

    // =========================================================================
    // БАЗОВЫЕ ТЕСТЫ
    // =========================================================================

    #[test]
    fn test_header_size() {
        // Header должен занимать ровно 5 байт в памяти
        assert_eq!(std::mem::size_of::<Header>(), Header::SIZE);
        assert_eq!(std::mem::size_of::<Version>(), 1);
        assert_eq!(std::mem::size_of::<PayloadType>(), 1);
        assert_eq!(std::mem::size_of::<Algorithm>(), 1);
        assert_eq!(std::mem::size_of::<KeyId>(), 1);
    }

    #[test]
    fn test_header_creation() {
        let header = test_header();

        assert_eq!(header.version as u8, 1);
        assert_eq!(header.payload_type as u8, 1);
        assert_eq!(header.algorithm as u8, 1);
        assert_eq!(header.key_id.0, 42);
        assert_eq!(header.flags, Flags(0b10101010));
    }

    // =========================================================================
    // ТЕСТЫ ПАРСИНГА ЗАГОЛОВКА ИЗ БАЙТ
    // =========================================================================

    #[test]
    fn test_header_extract() {
        let header = test_header();
        let bytes = &header.as_bytes();

        let extracted = Header::from_bytes(bytes).unwrap();
        assert_eq!(extracted.version, header.version);
        assert_eq!(extracted.payload_type, header.payload_type);
        assert_eq!(extracted.algorithm, header.algorithm);
        assert_eq!(extracted.key_id.0, header.key_id.0);
        assert_eq!(extracted.flags, header.flags);
    }

    #[test]
    fn test_header_extract_remain() {
        let header = test_header();
        let mut data = Vec::with_capacity(Header::SIZE + 10);
        data.extend_from_slice(unsafe {
            std::slice::from_raw_parts(&header as *const _ as *const u8, Header::SIZE)
        });
        data.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);

        let bytes = Bytes::from(data);
        let (extracted, remain) = Header::extract_remain(bytes).unwrap();

        assert_eq!(extracted.version, header.version);
        assert_eq!(remain.len(), 10);
        assert_eq!(&remain[..5], &[1, 2, 3, 4, 5]);
    }

    #[test]
    fn test_header_extract_too_short() {
        let bytes = Bytes::from(vec![1, 2, 3]);
        assert!(Header::from_slice(&bytes).is_none());
    }

    // =========================================================================
    // ТЕСТЫ СЕРИАЛИЗАЦИИ (ЧЕРЕЗ ВАШ КОДЕК)
    // =========================================================================

    #[test]
    fn test_header_encode_decode() {
        let original = test_header();

        // Используем ваш encode/decode с префиксом длины
        let bytes = encode(&original).unwrap();
        let decoded: Header = decode(&bytes).unwrap();

        assert_eq!(original.version, decoded.version);
        assert_eq!(original.payload_type, decoded.payload_type);
        assert_eq!(original.algorithm, decoded.algorithm);
        assert_eq!(original.key_id.0, decoded.key_id.0);
        assert_eq!(original.flags, decoded.flags);
    }

    #[test]
    fn test_header_to_from_bytes() {
        let original = test_header();

        let bytes: Bytes = to_bytes(&original).unwrap();
        let decoded: Header = from_bytes(&bytes).unwrap();

        assert_eq!(original.version, decoded.version);
    }

    // =========================================================================
    // ТЕСТЫ С ПЕРЕИСПОЛЬЗУЕМЫМ ENCODER
    // =========================================================================

    #[test]
    fn test_header_with_encoder() {
        let mut encoder = Encoder::new();
        let original = test_header();

        let encoded = encoder.encode(&original).unwrap();
        let decoded: Header = decode(encoded).unwrap();

        assert_eq!(original.version, decoded.version);
    }

    #[test]
    fn test_header_with_encoder_reuse() {
        let mut encoder = Encoder::new();

        for i in 0..10 {
            let header = Header {
                version: Version::V1,
                payload_type: PayloadType::Access,
                algorithm: Algorithm::Ed25519,
                key_id: KeyId(i),
                flags: Flags(i as u8),
            };

            let encoded = encoder.encode(&header).unwrap();
            let decoded: Header = decode(encoded).unwrap();

            assert_eq!(decoded.key_id.0, i);
            assert_eq!(decoded.flags, Flags(i as u8));
        }
    }

    // =========================================================================
    // ТЕСТЫ РАЗМЕРА И ВЫРАВНИВАНИЯ
    // =========================================================================

    #[test]
    fn test_header_memory_layout() {
        let header = test_header();

        // Проверяем что поля расположены подряд без выравнивания
        let bytes = unsafe {
            std::slice::from_raw_parts(
                &header as *const _ as *const u8,
                std::mem::size_of::<Header>(),
            )
        };

        // Должно быть 5 байт подряд
        assert_eq!(bytes.len(), Header::SIZE);

        // Проверяем значения байт
        assert_eq!(bytes[0], Version::V1 as u8);
        assert_eq!(bytes[1], PayloadType::Access as u8);
        assert_eq!(bytes[2], Algorithm::Ed25519 as u8);
        assert_eq!(bytes[3], 42);
        assert_eq!(bytes[4], 0b10101010);
    }

    #[test]
    fn test_header_as_bytes_conversion() {
        let header = test_header();

        // Ручная конвертация в байты
        let raw_bytes: [u8; Header::SIZE] = [
            header.version as u8,
            header.payload_type as u8,
            header.algorithm as u8,
            header.key_id.0,
            header.flags.0,
        ];

        // Проверяем через ваш кодек
        let encoded = encode(&header).unwrap();

        // декодируем и проверяем поля
        let decoded: Header = decode(&encoded).unwrap();
        assert_eq!(decoded.version as u8, raw_bytes[0]);
        assert_eq!(decoded.payload_type as u8, raw_bytes[1]);
        assert_eq!(decoded.algorithm as u8, raw_bytes[2]);
        assert_eq!(decoded.key_id.0, raw_bytes[3]);
        assert_eq!(decoded.flags.0, raw_bytes[4]);
    }

    // =========================================================================
    // ТЕСТЫ ГРАНИЧНЫХ ЗНАЧЕНИЙ
    // =========================================================================

    #[test]
    fn test_header_all_possible_values() {
        // Проверяем все возможные значения флагов
        for flags in 0..=255 {
            let header = Header {
                version: Version::V1,
                payload_type: PayloadType::Access,
                algorithm: Algorithm::Ed25519,
                key_id: KeyId(flags),
                flags: Flags(flags),
            };

            let bytes = encode(&header).unwrap();
            let decoded: Header = decode(&bytes).unwrap();

            assert_eq!(decoded.key_id.0, flags);
            assert_eq!(decoded.flags, Flags(flags));
        }
    }

    // =========================================================================
    // ТЕСТЫ С ДРУГИМИ ТИПАМИ TOKEN
    // =========================================================================

    #[test]
    fn test_all_token_types() {
        let token_types = PayloadType::all_types();

        for &token_type in &token_types {
            let header = Header {
                version: Version::V1,
                payload_type: token_type,
                algorithm: Algorithm::Ed25519,
                key_id: KeyId(1),
                flags: Flags::none(),
            };

            let bytes = encode(&header).unwrap();
            let decoded: Header = decode(&bytes).unwrap();

            assert_eq!(decoded.payload_type as u8, token_type as u8);
        }
    }

    // =========================================================================
    // ТЕСТЫ НА ОШИБКИ
    // =========================================================================

    #[test]
    fn test_header_invalid_decode() {
        // Слишком короткие данные
        let result: lib_protocol::codec::Result<Header> = decode(&[0x01, 0x02, 0x03]);
        assert!(result.is_err());

        // Правильная длина, но битые данные
        let bad_data = vec![0, 0, 0, 5, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];
        let result: lib_protocol::codec::Result<Header> = decode(&bad_data);
        assert!(result.is_err());
    }
}
