use rand::{TryRng, rngs::SysRng};

use crate::{
    random::{Random, TryRandom},
    secret::Secret32,
};

/// Структура фиксированного размера
/// Для хранения и валидации `Sha256` хэша

#[derive(Debug, Clone, Copy, Eq, Hash)]
pub struct Sha256Hash {
    b1: i32,
    b2: i32,
    b3: i32,
    b4: i32,
    b5: i32,
    b6: i32,
    b7: i32,
    b8: i32,
}

impl Sha256Hash {
    /// Константа для нулевого хэша
    pub const ZERO: Self = Self {
        b1: 0,
        b2: 0,
        b3: 0,
        b4: 0,
        b5: 0,
        b6: 0,
        b7: 0,
        b8: 0,
    };

    /// Размер в байтах
    pub const LEN: usize = 32;

    /// Создает из массива 32 байт (little-endian)
    pub const fn from_bytes(bytes: &[u8; Self::LEN]) -> Self {
        // Разбиваем 32 байта на 8 i32 (little-endian)
        let b1 = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let b2 = i32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        let b3 = i32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        let b4 = i32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
        let b5 = i32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let b6 = i32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        let b7 = i32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
        let b8 = i32::from_le_bytes([bytes[28], bytes[29], bytes[30], bytes[31]]);

        Self {
            b1,
            b2,
            b3,
            b4,
            b5,
            b6,
            b7,
            b8,
        }
    }

    /// Создает из слайса с проверкой длины
    pub const fn from_slice(slice: &[u8]) -> crate::Result<Self> {
        if slice.len() != 32 {
            return Err(crate::Error::InvalidSha256HashLength(slice.len()));
        }

        let b1 = i32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
        let b2 = i32::from_le_bytes([slice[4], slice[5], slice[6], slice[7]]);
        let b3 = i32::from_le_bytes([slice[8], slice[9], slice[10], slice[11]]);
        let b4 = i32::from_le_bytes([slice[12], slice[13], slice[14], slice[15]]);
        let b5 = i32::from_le_bytes([slice[16], slice[17], slice[18], slice[19]]);
        let b6 = i32::from_le_bytes([slice[20], slice[21], slice[22], slice[23]]);
        let b7 = i32::from_le_bytes([slice[24], slice[25], slice[26], slice[27]]);
        let b8 = i32::from_le_bytes([slice[28], slice[29], slice[30], slice[31]]);

        Ok(Self {
            b1,
            b2,
            b3,
            b4,
            b5,
            b6,
            b7,
            b8,
        })
    }

    /// Конвертирует обратно в массив байт (little-endian)
    pub const fn as_bytes_array(&self) -> [u8; Self::LEN] {
        let b1_bytes = self.b1.to_le_bytes();
        let b2_bytes = self.b2.to_le_bytes();
        let b3_bytes = self.b3.to_le_bytes();
        let b4_bytes = self.b4.to_le_bytes();
        let b5_bytes = self.b5.to_le_bytes();
        let b6_bytes = self.b6.to_le_bytes();
        let b7_bytes = self.b7.to_le_bytes();
        let b8_bytes = self.b8.to_le_bytes();

        [
            b1_bytes[0],
            b1_bytes[1],
            b1_bytes[2],
            b1_bytes[3],
            b2_bytes[0],
            b2_bytes[1],
            b2_bytes[2],
            b2_bytes[3],
            b3_bytes[0],
            b3_bytes[1],
            b3_bytes[2],
            b3_bytes[3],
            b4_bytes[0],
            b4_bytes[1],
            b4_bytes[2],
            b4_bytes[3],
            b5_bytes[0],
            b5_bytes[1],
            b5_bytes[2],
            b5_bytes[3],
            b6_bytes[0],
            b6_bytes[1],
            b6_bytes[2],
            b6_bytes[3],
            b7_bytes[0],
            b7_bytes[1],
            b7_bytes[2],
            b7_bytes[3],
            b8_bytes[0],
            b8_bytes[1],
            b8_bytes[2],
            b8_bytes[3],
        ]
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        // SAFETY: Sha256Hash имеет точно такую же память как [u8; 32]
        // 8 × i32 = 32 байта, выровнено правильно
        unsafe { &*(self as *const Self as *const [u8; 32]) }
    }

    /// Быстрое сравнение двух хэшей (constant-time)
    pub fn ct_eq(&self, other: &Self) -> bool {
        use subtle::ConstantTimeEq;

        let a = self.as_bytes();
        let b = other.as_bytes();
        a.ct_eq(b).into()
    }

    // сравнение с сырыми байтами
    pub fn ct_eq_bytes(&self, other_bytes: &[u8; 32]) -> bool {
        use subtle::ConstantTimeEq;
        let self_bytes = self.as_bytes();
        self_bytes.ct_eq(other_bytes).into()
    }

    /// Создает хэш из секрета (non-const версия)
    pub fn from_secret(secret: &Secret32) -> Self {
        use sha2::{Digest, Sha256};
        let hash: [u8; Self::LEN] = Sha256::digest(secret.as_bytes()).into();
        Self::from_bytes(&hash)
    }

    /// Проверяет секрет против хэша
    pub fn verify(&self, secret: &Secret32) -> bool {
        use sha2::{Digest, Sha256};
        use subtle::ConstantTimeEq;

        let computed: [u8; Self::LEN] = Sha256::digest(secret.as_bytes()).into();
        let self_bytes = self.as_bytes();

        self_bytes.ct_eq(&computed).into()
    }
}

// Реализуем From<[u8; 32]>
impl From<[u8; Self::LEN]> for Sha256Hash {
    fn from(bytes: [u8; Self::LEN]) -> Self {
        Self::from_bytes(&bytes)
    }
}

impl From<&[u8; Self::LEN]> for Sha256Hash {
    fn from(bytes: &[u8; Self::LEN]) -> Self {
        Self::from_bytes(bytes)
    }
}

// Для serde (исправленная версия)
impl serde::Serialize for Sha256Hash {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        if serializer.is_human_readable() {
            // Для JSON/etc - hex строка
            serializer.serialize_str(&hex::encode(self.as_bytes()))
        } else {
            // Для бинарных форматов (MessagePack) - байты
            let bytes = self.as_bytes();
            serializer.serialize_bytes(bytes)
        }
    }
}

impl<'de> serde::Deserialize<'de> for Sha256Hash {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct Visitor;

        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Sha256Hash;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("32 bytes as hex string or byte array")
            }

            // Для JSON (строки)
            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                let bytes = hex::decode(v).map_err(|_| E::custom("invalid hex"))?;

                if bytes.len() != 32 {
                    return Err(E::custom(format!(
                        "invalid length: expected 32 bytes, got {}",
                        bytes.len()
                    )));
                }

                let mut arr = [0u8; 32];
                arr.copy_from_slice(&bytes);
                Ok(Sha256Hash::from_bytes(&arr))
            }

            // Для MessagePack (байты)
            fn visit_bytes<E>(self, v: &[u8]) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                if v.len() != 32 {
                    return Err(E::custom(format!(
                        "invalid length: expected 32 bytes, got {}",
                        v.len()
                    )));
                }

                let mut arr = [0u8; 32];
                arr.copy_from_slice(v);
                Ok(Sha256Hash::from_bytes(&arr))
            }

            // Для String
            fn visit_string<E>(self, v: String) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                self.visit_str(&v)
            }
        }

        // ВАЖНО: выбираем метод на основе типа deserializer
        if deserializer.is_human_readable() {
            // Для JSON - используем строки
            deserializer.deserialize_str(Visitor)
        } else {
            // Для бинарных форматов - используем байты
            deserializer.deserialize_bytes(Visitor)
        }
    }
}

// Для Display
impl std::fmt::Display for Sha256Hash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", hex::encode(self.as_bytes()))
    }
}

impl PartialEq for Sha256Hash {
    fn eq(&self, other: &Self) -> bool {
        self.ct_eq(other)
    }
}

// Для Default (нулевой хэш)
impl Default for Sha256Hash {
    fn default() -> Self {
        Self {
            b1: 0,
            b2: 0,
            b3: 0,
            b4: 0,
            b5: 0,
            b6: 0,
            b7: 0,
            b8: 0,
        }
    }
}

impl TryRandom for Sha256Hash {
    fn try_rand() -> crate::Result<Self> {
        let mut bytes = [0u8; Self::LEN];
        SysRng.try_fill_bytes(&mut bytes)?;
        Ok(Self::from_bytes(&bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_roundtrip() {
        let original = [
            1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
            24, 25, 26, 27, 28, 29, 30, 31, 32,
        ];

        let hash = Sha256Hash::from_bytes(&original);
        let bytes = hash.as_bytes();

        assert_eq!(&original[..], &bytes[..]);
    }

    #[test]
    fn test_messagepack_serialization() {
        let hash = Sha256Hash::try_rand().expect("sha256hash gen failed");

        let bytes = rmp_serde::to_vec(&hash).unwrap();

        // Проверяем что это bin8
        assert_eq!(bytes[0], 0xc4, "Должен быть bin8");
        assert_eq!(bytes[1], 32, "Длина 32 байта");

        // Данные идут после заголовка
        let data = &bytes[2..];
        assert_eq!(data, hash.as_bytes());

        // Десериализация
        let deserialized: Sha256Hash = rmp_serde::from_slice(&bytes).unwrap();
        assert_eq!(hash, deserialized);
    }

    #[test]
    fn test_from_secret_and_verify() {
        let secret = Secret32::from_bytes([42u8; 32]);

        let hash = Sha256Hash::from_secret(&secret);

        assert!(hash.verify(&secret));

        let wrong_secret = Secret32::from_bytes([43u8; 32]);

        assert!(!hash.verify(&wrong_secret));
    }

    #[test]
    fn test_serde_json() {
        let secret = Secret32::from_bytes([1u8; 32]);
        let hash = Sha256Hash::from_secret(&secret);
        let json = serde_json::to_string(&hash).unwrap();
        let deserialized: Sha256Hash = serde_json::from_str(&json).unwrap();

        assert_eq!(hash.as_bytes(), deserialized.as_bytes());
    }
}
