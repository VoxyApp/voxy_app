//! Модуль для работы с битовой маской данных пользователя (16 бит)
//!
//! Используется в Id токенах для указания, какие данные о пользователе
//! могут быть раскрыты клиентскому приложению.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::ops::{BitAnd, BitOr, BitXor, Not};

/// 16-битная маска для указания разрешенных к выдаче данных пользователя
///
/// Используется в OIDC Id токенах для контроля раскрытия персональной информации.
/// Позволяет клиенту запросить определенные данные, а серверу - ограничить их выдачу.
///
/// # Пример
/// ```
/// use lib_token::UserDataMask;
/// let mut mask = UserDataMask::empty();
/// mask = mask.include(UserDataMask::NAME | UserDataMask::EMAIL);
///
/// if mask.contains(UserDataMask::NAME) {
///     // включаем имя в ответ
/// }
/// ```
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UserDataMask(pub u16);

impl UserDataMask {
    // ========== ПРЕДОПРЕДЕЛЕННЫЕ МАСКИ ==========

    /// Пустая маска (нет данных)
    pub const NONE: Self = Self(0);

    /// Все поля (максимальное раскрытие)
    pub const ALL: Self = Self(0xFFFF);

    // --- Основные поля пользователя ---

    /// Имя пользователя
    pub const NAME: Self = Self(1 << 0);

    /// Email адрес
    pub const EMAIL: Self = Self(1 << 1);

    /// Аватар/фото профиля
    pub const PICTURE: Self = Self(1 << 2);

    /// Номер телефона
    pub const PHONE: Self = Self(1 << 3);

    // --- Расширенная информация ---

    /// Дата рождения
    pub const BIRTHDATE: Self = Self(1 << 4);

    /// Пол
    pub const GENDER: Self = Self(1 << 5);

    /// Локаль (язык/регион)
    pub const LOCALE: Self = Self(1 << 6);

    /// URL профиля
    pub const PROFILE_URL: Self = Self(1 << 7);

    /// Часовой пояс
    pub const TIMEZONE: Self = Self(1 << 8);

    /// Статус/занятость
    pub const STATUS: Self = Self(1 << 9);

    /// О себе (биография)
    pub const BIO: Self = Self(1 << 10);

    /// Сайт/блог
    pub const WEBSITE: Self = Self(1 << 11);

    /// Социальные сети
    pub const SOCIAL: Self = Self(1 << 12);

    // --- Часто используемые комбинации ---

    /// Базовая информация (имя, email, аватар)
    pub const BASIC: Self = Self(Self::NAME.0 | Self::EMAIL.0 | Self::PICTURE.0);

    /// Контактная информация (email, телефон, соцсети)
    pub const CONTACT: Self = Self(Self::EMAIL.0 | Self::PHONE.0 | Self::SOCIAL.0);

    /// Профиль (все публичные поля)
    pub const PROFILE: Self =
        Self(Self::NAME.0 | Self::PICTURE.0 | Self::STATUS.0 | Self::BIO.0 | Self::WEBSITE.0);

    /// Вся персональная информация (private)
    pub const PRIVATE: Self = Self(
        Self::BIRTHDATE.0 | Self::GENDER.0 | Self::PHONE.0 | Self::TIMEZONE.0 | Self::LOCALE.0,
    );

    // ========== КОНСТРУКТОРЫ ==========

    /// Создает пустую маску
    pub const fn empty() -> Self {
        Self(0)
    }

    /// Создает маску из значения u16
    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    /// Создает маску из байтов (little-endian)
    pub const fn from_le_bytes(bytes: [u8; 2]) -> Self {
        Self(u16::from_le_bytes(bytes))
    }

    /// Создает маску из байтов (big-endian)
    pub const fn from_be_bytes(bytes: [u8; 2]) -> Self {
        Self(u16::from_be_bytes(bytes))
    }

    /// Создает маску со всеми установленными битами
    pub const fn all() -> Self {
        Self(!0u16)
    }

    // ========== ПРЕОБРАЗОВАНИЯ ==========

    /// Возвращает значение как u16
    pub const fn to_bits(&self) -> u16 {
        self.0
    }

    /// Возвращает байтовое представление (little-endian)
    pub const fn to_le_bytes(&self) -> [u8; 2] {
        self.0.to_le_bytes()
    }

    /// Возвращает байтовое представление (big-endian)
    pub const fn to_be_bytes(&self) -> [u8; 2] {
        self.0.to_be_bytes()
    }

    // ========== ОПЕРАЦИИ С БИТАМИ ==========

    /// Проверяет, содержит ли маска указанные биты
    pub const fn contains(&self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Проверяет, содержит ли маска хотя бы один из указанных битов
    pub const fn intersects(&self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    /// Проверяет, пустая ли маска
    pub const fn is_empty(&self) -> bool {
        self.0 == 0
    }

    /// Проверяет, содержит ли маска все возможные биты
    pub const fn is_all(&self) -> bool {
        self.0 == !0u16
    }

    /// Добавляет биты к маске (возвращает новую маску)
    pub const fn include(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Убирает биты из маски (возвращает новую маску)
    pub const fn exclude(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Оставляет только пересекающиеся биты
    pub const fn intersect(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// Инвертирует маску
    pub const fn invert(self) -> Self {
        Self(!self.0)
    }

    /// Подсчитывает количество установленных битов
    pub const fn count_ones(&self) -> u32 {
        self.0.count_ones()
    }
}

// ========== ТРЕЙТЫ ПО УМОЛЧАНИЮ ==========

impl Default for UserDataMask {
    fn default() -> Self {
        Self::empty()
    }
}

// ========== БИТОВЫЕ ОПЕРАЦИИ ==========

impl BitAnd for UserDataMask {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl BitOr for UserDataMask {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl BitXor for UserDataMask {
    type Output = Self;

    fn bitxor(self, rhs: Self) -> Self::Output {
        Self(self.0 ^ rhs.0)
    }
}

impl Not for UserDataMask {
    type Output = Self;

    fn not(self) -> Self::Output {
        Self(!self.0)
    }
}

// ========== СЕРИАЛИЗАЦИЯ ==========

impl Serialize for UserDataMask {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if serializer.is_human_readable() {
            // Для JSON - число или hex строка
            if self.0 <= 0xFF {
                // Для маленьких чисел - просто число
                serializer.serialize_u16(self.0)
            } else {
                // Для больших - hex строка для читаемости
                serializer.serialize_str(&format!("0x{:04x}", self.0))
            }
        } else {
            // Для бинарных форматов (MessagePack) - 2 байта
            serializer.serialize_bytes(&self.to_le_bytes())
        }
    }
}

impl<'de> Deserialize<'de> for UserDataMask {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct Visitor;

        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = UserDataMask;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("16-bit permission mask as number, hex string, or 2 bytes")
            }

            // Для бинарных форматов (MessagePack)
            fn visit_bytes<E>(self, v: &[u8]) -> Result<UserDataMask, E>
            where
                E: serde::de::Error,
            {
                if v.len() != 2 {
                    return Err(E::custom(format!(
                        "UserDataMask must be exactly 2 bytes, got {}",
                        v.len()
                    )));
                }
                let mut bytes = [0u8; 2];
                bytes.copy_from_slice(v);
                Ok(UserDataMask::from_le_bytes(bytes))
            }

            // Для JSON как число (u8)
            fn visit_u8<E>(self, v: u8) -> Result<UserDataMask, E>
            where
                E: serde::de::Error,
            {
                Ok(UserDataMask::from_bits(v as u16))
            }

            // Для JSON как число (u16)
            fn visit_u16<E>(self, v: u16) -> Result<UserDataMask, E>
            where
                E: serde::de::Error,
            {
                Ok(UserDataMask::from_bits(v))
            }

            // Для JSON как число (u32, u64 - но обрезаем до u16)
            fn visit_u64<E>(self, v: u64) -> Result<UserDataMask, E>
            where
                E: serde::de::Error,
            {
                if v > 0xFFFF {
                    Err(E::custom(format!(
                        "Value {} too large for UserDataMask (max 65535)",
                        v
                    )))
                } else {
                    Ok(UserDataMask::from_bits(v as u16))
                }
            }

            // Для JSON как строка (hex или decimal)
            fn visit_str<E>(self, v: &str) -> Result<UserDataMask, E>
            where
                E: serde::de::Error,
            {
                let v = v.trim().trim_matches('"');

                if let Some(hex) = v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
                    // Hex формат
                    u16::from_str_radix(hex, 16)
                        .map(UserDataMask::from_bits)
                        .map_err(|_| E::custom(format!("Invalid hex value: {}", v)))
                } else if v.chars().all(|c| c.is_ascii_hexdigit()) {
                    // Может быть hex без префикса
                    u16::from_str_radix(v, 16)
                        .map(UserDataMask::from_bits)
                        .or_else(|_| {
                            // Или десятичное
                            v.parse::<u16>()
                                .map(UserDataMask::from_bits)
                                .map_err(|_| E::custom(format!("Invalid number: {}", v)))
                        })
                } else {
                    // Десятичное число
                    v.parse::<u16>()
                        .map(UserDataMask::from_bits)
                        .map_err(|_| E::custom(format!("Invalid number: {}", v)))
                }
            }
        }

        if deserializer.is_human_readable() {
            deserializer.deserialize_any(Visitor)
        } else {
            deserializer.deserialize_bytes(Visitor)
        }
    }
}

// ========== ФОРМАТИРОВАНИЕ ==========

impl fmt::Display for UserDataMask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if f.alternate() {
            // Альтернативный формат (#) - только префикс, без ведущих нулей
            write!(f, "0b{:b}", self.0) // ← убрали ведущие нули
        } else if let Some(width) = f.width() {
            // С указанием ширины - добавляем ведущие нули
            write!(f, "{:0width$b}", self.0, width = width)
        } else {
            // По умолчанию - hex с ведущими нулями
            write!(f, "0x{:04x}", self.0)
        }
    }
}

impl fmt::Binary for UserDataMask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Binary::fmt(&self.0, f)
    }
}

impl fmt::LowerHex for UserDataMask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::LowerHex::fmt(&self.0, f)
    }
}

impl fmt::UpperHex for UserDataMask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::UpperHex::fmt(&self.0, f)
    }
}

// ========== ТЕСТЫ ==========

#[cfg(test)]
mod tests {
    use super::*;
    use rmp_serde::{from_slice, to_vec};

    #[test]
    fn test_basic_operations() {
        let mask = UserDataMask::NAME | UserDataMask::EMAIL;

        assert!(mask.contains(UserDataMask::NAME));
        assert!(mask.contains(UserDataMask::EMAIL));
        assert!(!mask.contains(UserDataMask::PHONE));
        assert!(mask.intersects(UserDataMask::NAME));
        assert!(mask.intersects(UserDataMask::EMAIL));
        assert!(!mask.intersects(UserDataMask::PHONE));
    }

    #[test]
    fn test_include_exclude() {
        let mask = UserDataMask::empty()
            .include(UserDataMask::NAME)
            .include(UserDataMask::EMAIL);

        assert!(mask.contains(UserDataMask::NAME));
        assert!(mask.contains(UserDataMask::EMAIL));

        let mask = mask.exclude(UserDataMask::NAME);
        assert!(!mask.contains(UserDataMask::NAME));
        assert!(mask.contains(UserDataMask::EMAIL));
    }

    #[test]
    fn test_bit_ops() {
        let a = UserDataMask::NAME | UserDataMask::EMAIL;
        let b = UserDataMask::EMAIL | UserDataMask::PHONE;

        assert_eq!((a & b).0, UserDataMask::EMAIL.0);
        assert_eq!(
            (a | b).0,
            (UserDataMask::NAME | UserDataMask::EMAIL | UserDataMask::PHONE).0
        );
        assert_eq!((!a).0, !UserDataMask::NAME.0 & !UserDataMask::EMAIL.0);
    }

    #[test]
    #[cfg(feature = "json")]
    fn test_serialization_json_number() {
        let mask = UserDataMask::NAME | UserDataMask::EMAIL;

        let json = serde_json::to_string(&mask).unwrap();
        println!("JSON number: {}", json);

        let deserialized: UserDataMask = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, mask);
    }

    #[test]
    #[cfg(feature = "json")]
    fn test_serialization_json_hex() {
        let mask = UserDataMask::ALL;

        let json = serde_json::to_string(&mask).unwrap();
        println!("JSON hex: {}", json);

        let deserialized: UserDataMask = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, mask);
    }

    #[test]
    #[cfg(feature = "json")]
    fn test_serialization_json_string() {
        let mask = UserDataMask::NAME | UserDataMask::EMAIL;

        // Явная hex строка
        let json = "\"0x0003\"";
        let deserialized: UserDataMask = serde_json::from_str(json).unwrap();
        assert_eq!(deserialized, mask);

        // Hex без префикса
        let json = "\"03\"";
        let deserialized: UserDataMask = serde_json::from_str(json).unwrap();
        assert_eq!(deserialized, mask);
    }

    #[test]
    fn test_serialization_messagepack() {
        let mask = UserDataMask::NAME | UserDataMask::EMAIL;

        let bytes = to_vec(&mask).unwrap();
        println!("MessagePack bytes: {:02x?}", bytes);

        assert_eq!(bytes[0], 0xC4, "bin8 type");
        assert_eq!(bytes[1], 2, "2 bytes");
        assert_eq!(bytes.len(), 1 + 1 + 2, "Total length");

        let expected = mask.to_le_bytes();
        assert_eq!(&bytes[2..], &expected[..]);

        let deserialized: UserDataMask = from_slice(&bytes).unwrap();
        assert_eq!(deserialized, mask);
    }

    #[test]
    fn test_formatting() {
        let mask = UserDataMask::NAME | UserDataMask::EMAIL; // 3 (0b11)

        // Display
        assert_eq!(format!("{}", mask), "0x0003"); // hex с ведущими нулями
        assert_eq!(format!("{:#}", mask), "0b11"); // binary с префиксом
        assert_eq!(format!("{:04x}", mask), "0003"); // hex с шириной
        assert_eq!(format!("{:016b}", mask), "0000000000000011"); // binary с шириной

        // Binary
        assert_eq!(format!("{:b}", mask), "11");
        assert_eq!(format!("{:#b}", mask), "0b11");
        assert_eq!(format!("{:016b}", mask), "0000000000000011");

        // LowerHex
        assert_eq!(format!("{:x}", mask), "3");
        assert_eq!(format!("{:#x}", mask), "0x3");
        assert_eq!(format!("{:04x}", mask), "0003");

        // UpperHex
        assert_eq!(format!("{:X}", mask), "3");
        assert_eq!(format!("{:#X}", mask), "0x3");
        assert_eq!(format!("{:04X}", mask), "0003");
    }

    #[test]
    fn test_predefined_combinations() {
        let basic = UserDataMask::BASIC;
        assert!(basic.contains(UserDataMask::NAME));
        assert!(basic.contains(UserDataMask::EMAIL));
        assert!(basic.contains(UserDataMask::PICTURE));
        assert!(!basic.contains(UserDataMask::PHONE));

        let contact = UserDataMask::CONTACT;
        assert!(contact.contains(UserDataMask::EMAIL));
        assert!(contact.contains(UserDataMask::PHONE));
        assert!(contact.contains(UserDataMask::SOCIAL));
        assert!(!contact.contains(UserDataMask::NAME));
    }
}
