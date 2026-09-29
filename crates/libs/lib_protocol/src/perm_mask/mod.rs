//! Модуль для работы с битовой маской разрешений (128 бит)
//!
//! Предоставляет тип `PermMask` для хранения 128-битной маски разрешений
//! с удобными методами для работы с битами.

#![allow(unused)]

use lib_sqlx::{AsDb, FromDb};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::ops::{BitAnd, BitOr, BitXor, Not};
use uuid::Uuid;

// 0-15
mod auth;
pub use auth::AuthView;

// 16-31
mod account;
pub use account::AccountView;

// 32-47
mod server;
pub use server::ServerView;

// 48-63
mod channel;
pub use channel::ChannelView;

// 64-79
mod chat;
pub use chat::ChatView;

// 80-95
mod voice;
pub use voice::VoiceView;

// 96-111
mod dm;
pub use dm::DmView;

// 112-127
mod activity;
pub use activity::ActivityView;

/// 128-битная маска разрешений
///
/// Хранится как u128 для эффективных битовых операций.
/// Сериализуется как 16 байт для MessagePack и как число для JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermMask(pub u128);

impl AsDb<[u8; 16]> for PermMask {
    #[inline(always)]
    fn as_db(self) -> [u8; 16] {
        self.to_bytes()
    }
}

impl FromDb<[u8; 16]> for PermMask {
    #[inline(always)]
    fn from_db(value: [u8; 16]) -> Self {
        PermMask::from_bytes(value)
    }
}

#[cfg(feature = "scylla")]
impl From<PermMask> for charybdis::types::Blob {
    fn from(mask: PermMask) -> Self {
        charybdis::types::Blob::from(mask.0.to_le_bytes())
    }
}

#[cfg(feature = "scylla")]
impl TryFrom<charybdis::types::Blob> for PermMask {
    type Error = super::Error;

    fn try_from(blob: charybdis::types::Blob) -> super::Result<Self> {
        let bytes: &[u8] = blob.as_ref();
        if bytes.len() != 16 {
            return Err(super::Error::InvalidPermMask);
        }
        let mut arr = [0u8; 16];
        arr.copy_from_slice(bytes);
        Ok(PermMask(u128::from_le_bytes(arr)))
    }
}

impl PermMask {
    // View для работы с правами авторизации (0-15)
    pub fn auth_view(&mut self) -> AuthView<'_> {
        AuthView::new(self)
    }

    // View для работы с аккаунтом (16-31)
    pub fn account_view(&mut self) -> AccountView<'_> {
        AccountView::new(self)
    }

    // View для работы с сервером (32-47)
    pub fn server_view(&mut self) -> ServerView<'_> {
        ServerView::new(self)
    }

    // View для работы с каналами (48-63)
    pub fn channel_view(&mut self) -> ChannelView<'_> {
        ChannelView::new(self)
    }

    // View для работы с чатами (64-79)
    pub fn chat_view(&mut self) -> ChatView<'_> {
        ChatView::new(self)
    }

    // View для работы с голосом (80-95)
    pub fn voice_view(&mut self) -> VoiceView<'_> {
        VoiceView::new(self)
    }

    // View для работы с личными сообщениями (96-111)
    pub fn dm_view(&mut self) -> DmView<'_> {
        DmView::new(self)
    }

    /// View для прав активностей (биты 112-127)
    pub fn activity_view(&mut self) -> ActivityView<'_> {
        ActivityView::new(self)
    }

    pub const fn is_empty(&self) -> bool {
        self.count_bits() == 0
    }
}

impl PermMask {
    /// Создает новую маску из u128
    pub const fn from_bits(mask: u128) -> Self {
        Self(mask)
    }

    pub const fn as_uuid(&self) -> Uuid {
        Uuid::from_u128(self.0)
    }

    /// Создает пустую маску (все биты = 0)
    pub const fn none() -> Self {
        Self(0)
    }

    pub fn to_hex(&self) -> String {
        hex::encode(&self.to_bytes())
    }

    pub fn from_hex(s: &str) -> crate::Result<Self> {
        let bytes = hex::decode(s).map_err(|_| crate::Error::InvalidPermMask)?;
        let mut arr = [0u8; 16];
        arr.copy_from_slice(&bytes);
        Ok(PermMask::from_bytes(arr)) // LE -> u128
    }

    /// Создает маску со всеми установленными битами
    pub const fn all() -> Self {
        Self(!0u128)
    }

    /// Преобразует в u128
    pub const fn to_bits(&self) -> u128 {
        self.0
    }

    /// Получает байтовое представление (16 байт)
    pub const fn to_bytes(&self) -> [u8; 16] {
        self.0.to_le_bytes()
    }

    /// Создает из байтового представления
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(u128::from_le_bytes(bytes))
    }

    /// Проверяет, установлен ли бит на указанной позиции
    pub const fn has_bit(&self, bit: u8) -> bool {
        if bit >= 128 {
            return false;
        }
        (self.0 & (1 << bit)) != 0
    }

    /// Устанавливает бит на указанной позиции
    pub const fn set_bit(&mut self, bit: u8) {
        if bit < 128 {
            self.0 |= 1 << bit;
        }
    }

    /// Снимает бит на указанной позиции
    pub const fn clear_bit(&mut self, bit: u8) {
        if bit < 128 {
            self.0 &= !(1 << bit);
        }
    }

    /// Проверяет, есть ли хотя бы один из указанных битов
    pub const fn has_any(&self, bits: u128) -> bool {
        (self.0 & bits) != 0
    }

    /// Проверяет, есть ли все указанные биты
    pub const fn has_all(&self, bits: u128) -> bool {
        (self.0 & bits) == bits
    }

    pub const fn count_bits(&self) -> u32 {
        self.0.count_ones()
    }

    /// Проверяет, есть ли хотя бы один из битов в маске
    pub const fn has_any_mask(&self, mask: PermMask) -> bool {
        (self.0 & mask.0) != 0
    }

    /// Проверяет, есть ли все биты из маски
    pub const fn has_all_mask(&self, mask: PermMask) -> bool {
        (self.0 & mask.0) == mask.0
    }
}

impl Default for PermMask {
    fn default() -> Self {
        Self::none()
    }
}

// ========== КАСТОМНАЯ СЕРИАЛИЗАЦИЯ ==========
impl Serialize for PermMask {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if serializer.is_human_readable() {
            // Для JSON - hex строка из LE байт
            serializer.serialize_str(&hex::encode(self.to_bytes())) // ← LE!
        } else {
            // Для MessagePack - как 16 байт LE
            serializer.serialize_bytes(&self.to_bytes())
        }
    }
}

impl<'de> Deserialize<'de> for PermMask {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct PermMaskVisitor;

        impl<'de> serde::de::Visitor<'de> for PermMaskVisitor {
            type Value = PermMask;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("32-character hex string (16 bytes)")
            }

            fn visit_str<E>(self, v: &str) -> Result<PermMask, E>
            where
                E: serde::de::Error,
            {
                let v = v.trim().trim_matches('"');

                // Всегда ожидаем 32 символа hex
                if v.len() != 32 {
                    return Err(E::custom(format!(
                        "PermMask must be 32 hex chars, got {}",
                        v.len()
                    )));
                }

                let bytes = hex::decode(v).map_err(|_| E::custom("Invalid hex"))?;
                let mut arr = [0u8; 16];
                arr.copy_from_slice(&bytes);
                Ok(PermMask(u128::from_le_bytes(arr))) // little-endian!
            }

            // Для совместимости с бинарными форматами
            fn visit_bytes<E>(self, v: &[u8]) -> Result<PermMask, E>
            where
                E: serde::de::Error,
            {
                if v.len() != 16 {
                    return Err(E::custom("PermMask must be 16 bytes"));
                }
                let mut arr = [0u8; 16];
                arr.copy_from_slice(v);
                Ok(PermMask(u128::from_le_bytes(arr)))
            }
        }

        // Всегда используем строковый десериализатор для human_readable
        if deserializer.is_human_readable() {
            deserializer.deserialize_str(PermMaskVisitor)
        } else {
            deserializer.deserialize_bytes(PermMaskVisitor)
        }
    }
}

// =============================================

// Бинарные операции остаются без изменений
impl BitAnd for PermMask {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl BitOr for PermMask {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl BitXor for PermMask {
    type Output = Self;

    fn bitxor(self, rhs: Self) -> Self::Output {
        Self(self.0 ^ rhs.0)
    }
}

impl Not for PermMask {
    type Output = Self;

    fn not(self) -> Self::Output {
        Self(!self.0)
    }
}

// Форматирование
impl fmt::Display for PermMask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if f.alternate() {
            write!(f, "0b{:b}", self.0)
        } else if let Some(width) = f.width() {
            write!(f, "{:0width$b}", self.0, width = width)
        } else {
            write!(f, "{:b}", self.0)
        }
    }
}

impl fmt::Binary for PermMask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Binary::fmt(&self.0, f)
    }
}

impl fmt::LowerHex for PermMask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::LowerHex::fmt(&self.0, f)
    }
}

impl fmt::UpperHex for PermMask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::UpperHex::fmt(&self.0, f)
    }
}

impl fmt::Octal for PermMask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Octal::fmt(&self.0, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmp_serde::{from_slice, to_vec};

    #[test]
    fn test_from_to_u128() {
        let original: u128 = 0b1010_0101;
        let mask = PermMask::from_bits(original);
        assert_eq!(mask.to_bits(), original);
    }

    #[test]
    fn test_bit_operations() {
        let mut mask = PermMask::none();
        assert!(!mask.has_bit(0));

        mask.set_bit(5);
        assert!(mask.has_bit(5));
        assert!(!mask.has_bit(0));

        mask.clear_bit(5);
        assert!(!mask.has_bit(5));
    }

    #[test]
    fn test_serialization_json() {
        let mask = PermMask::from_bits(0xDEADBEEF);

        // Теперь JSON всегда 32 символа
        let json = serde_json::to_string(&mask).unwrap();
        println!("JSON: {}", json); // "000000000000000000000000deadbeef"

        // Должно работать!
        let deserialized: PermMask = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.0, mask.0);
    }

    #[test]
    fn test_serialization_json_large() {
        let large = 0xDEADBEEFDEADBEEFDEADu128;
        let mask = PermMask::from_bits(large);

        let json = serde_json::to_string(&mask).unwrap();
        println!("JSON large: {}", json); // "000000000000deadbeefdeadbeefdead"

        let deserialized: PermMask = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.0, large);
    }

    #[test]
    fn test_serialization_messagepack() {
        let mask = PermMask::from_bits(0xDEADBEEFDEADBEEF);

        // Сериализуем в MessagePack
        let bytes = to_vec(&mask).unwrap();
        println!("MessagePack bytes: {:02x?}", bytes);

        // Проверяем что это bin8 (0xC4) с длиной 16
        assert_eq!(bytes[0], 0xC4, "Should be bin8 type");
        assert_eq!(bytes[1], 16, "Should have length 16");
        assert_eq!(bytes.len(), 1 + 1 + 16, "Total length should be 18 bytes");

        // Проверяем что данные - наши 16 байт в little-endian
        let expected_bytes = mask.0.to_le_bytes();
        assert_eq!(&bytes[2..], &expected_bytes[..]);

        // Десериализуем обратно
        let deserialized: PermMask = from_slice(&bytes).unwrap();
        assert_eq!(deserialized.0, mask.0);
    }

    #[test]
    fn test_serialization_messagepack_all_formats() {
        let test_values = [
            0u128,
            1u128,
            0xFFu128,
            0xDEADBEEFu128,
            0xDEADBEEFDEADBEEFu128,
            !0u128, // все биты установлены
        ];

        for &value in &test_values {
            let mask = PermMask::from_bits(value);

            // Сериализация
            let bytes = to_vec(&mask).unwrap();

            // Проверка структуры
            assert_eq!(bytes[0], 0xC4, "bin8 type");
            assert_eq!(bytes[1], 16, "16 bytes");

            // Проверка данных
            let expected = value.to_le_bytes();
            assert_eq!(&bytes[2..], &expected[..]);

            // Десериализация
            let deserialized: PermMask = from_slice(&bytes).unwrap();
            assert_eq!(deserialized.0, value);
        }
    }

    #[test]
    fn test_serialization_messagepack_edge_cases() {
        // Тест с минимальным значением
        let min = PermMask::from_bits(0);
        let bytes = to_vec(&min).unwrap();
        assert_eq!(&bytes[2..], &[0u8; 16]);

        // Тест с максимальным значением
        let max = PermMask::from_bits(!0u128);
        let bytes = to_vec(&max).unwrap();
        assert_eq!(&bytes[2..], &[0xFFu8; 16]);

        // Roundtrip
        let deserialized_min: PermMask = from_slice(&bytes).unwrap();
        assert_eq!(deserialized_min.0, max.0);
    }

    #[test]
    fn test_serialization_messagepack_with_views() {
        let mut mask = PermMask::from_bits(0);

        // Устанавливаем некоторые права через view
        mask.auth_view().set_login();
        mask.chat_view().set_send();
        mask.voice_view().set_speak();

        // Сериализуем
        let bytes = to_vec(&mask).unwrap();

        // Десериализуем
        let mut deserialized: PermMask = from_slice(&bytes).unwrap();

        // Проверяем что права сохранились
        assert!(deserialized.auth_view().can_login());
        assert!(deserialized.chat_view().can_send());
        assert!(deserialized.voice_view().can_speak());
    }

    #[test]
    fn test_formatting() {
        let mask = PermMask::from_bits(0b1010_0101);

        assert_eq!(format!("{}", mask), "10100101");
        assert_eq!(format!("{:#b}", mask), "0b10100101");
        assert_eq!(format!("{:016b}", mask), "0000000010100101");
        assert_eq!(format!("{:x}", mask), "a5");
        assert_eq!(format!("{:X}", mask), "A5");
    }
}
