//! Модуль для работы с битовой маской данных пользователя (16 бит)
//!
//! Используется в Id токенах для указания, какие данные о пользователе
//! могут быть раскрыты клиентскому приложению.

use lib_codec::Codec;
use std::fmt;
use std::ops::{BitAnd, BitOr, BitXor, Not};

/// 16-битная маска для указания разрешенных к выдаче данных пользователя
///
/// Используется в OIDC Id токенах для контроля раскрытия персональной информации.
/// Позволяет клиенту запросить определенные данные, а серверу - ограничить их выдачу.
///
/// # Пример
/// ```
/// use lib_token_codec::UserDataMask;
/// let mut mask = UserDataMask::empty();
/// mask = mask.include(UserDataMask::NAME | UserDataMask::EMAIL);
///
/// if mask.contains(UserDataMask::NAME) {
///     // включаем имя в ответ
/// }
/// ```
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, lib_codec::Codec)]
#[codec(mp, flat, transparent)]
pub struct UserDataMask(pub u16);

impl UserDataMask {
    // ========== ПРЕДОПРЕДЕЛЕННЫЕ МАСКИ ==========
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self(!0);
    pub const NAME: Self = Self(1 << 0);
    pub const EMAIL: Self = Self(1 << 1);
    pub const PICTURE: Self = Self(1 << 2);
    pub const PHONE: Self = Self(1 << 3);
    pub const BIRTHDATE: Self = Self(1 << 4);
    pub const GENDER: Self = Self(1 << 5);
    pub const LOCALE: Self = Self(1 << 6);
    pub const PROFILE_URL: Self = Self(1 << 7);
    pub const TIMEZONE: Self = Self(1 << 8);
    pub const STATUS: Self = Self(1 << 9);
    pub const BIO: Self = Self(1 << 10);
    pub const WEBSITE: Self = Self(1 << 11);
    pub const SOCIAL: Self = Self(1 << 12);

    pub const BASIC: Self = Self(Self::NAME.0 | Self::EMAIL.0 | Self::PICTURE.0);
    pub const CONTACT: Self = Self(Self::EMAIL.0 | Self::PHONE.0 | Self::SOCIAL.0);
    pub const PROFILE: Self =
        Self(Self::PROFILE_URL.0 | Self::TIMEZONE.0 | Self::STATUS.0 | Self::BIO.0);
    pub const PRIVATE: Self = Self(Self::WEBSITE.0);

    pub const fn empty() -> Self {
        Self(0)
    }

    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    pub const fn from_le_bytes(bytes: [u8; 2]) -> Self {
        Self(u16::from_le_bytes(bytes))
    }

    pub const fn from_be_bytes(bytes: [u8; 2]) -> Self {
        Self(u16::from_be_bytes(bytes))
    }

    pub const fn all() -> Self {
        Self(!0)
    }

    pub const fn to_bits(self) -> u16 {
        self.0
    }

    pub const fn to_le_bytes(self) -> [u8; 2] {
        self.0.to_le_bytes()
    }

    pub const fn to_be_bytes(self) -> [u8; 2] {
        self.0.to_be_bytes()
    }

    pub const fn contains(self, field: Self) -> bool {
        (self.0 & field.0) == field.0
    }

    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn is_all(self) -> bool {
        self.0 == !0
    }

    pub const fn include(mut self, field: Self) -> Self {
        self.0 |= field.0;
        self
    }

    pub const fn exclude(mut self, field: Self) -> Self {
        self.0 &= !field.0;
        self
    }

    pub const fn intersect(mut self, other: Self) -> Self {
        self.0 &= other.0;
        self
    }

    pub const fn invert(self) -> Self {
        Self(!self.0)
    }

    pub const fn count_ones(self) -> u32 {
        self.0.count_ones()
    }
}

impl Default for UserDataMask {
    fn default() -> Self {
        Self::empty()
    }
}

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

impl fmt::Display for UserDataMask {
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

#[cfg(feature = "json")]
impl serde::Serialize for UserDataMask {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_u16(self.0)
    }
}

#[cfg(feature = "json")]
impl<'de> serde::Deserialize<'de> for UserDataMask {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = UserDataMask;
            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a u16")
            }
            fn visit_u8<E>(self, v: u8) -> Result<Self::Value, E> {
                Ok(UserDataMask(v as u16))
            }
            fn visit_u16<E>(self, v: u16) -> Result<Self::Value, E> {
                Ok(UserDataMask(v))
            }
            fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> {
                Ok(UserDataMask(v as u16))
            }
            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                v.parse::<u16>().map(UserDataMask).map_err(|_| E::custom("invalid u16"))
            }
        }
        deserializer.deserialize_u16(Visitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
   use lib_codec::{WireDecode, WireEncode};

    #[test]
    fn test_basic_operations() {
        let mut mask = UserDataMask::empty();
        mask = mask.include(UserDataMask::NAME);
        assert!(mask.contains(UserDataMask::NAME));
        assert!(!mask.contains(UserDataMask::EMAIL));
    }

    #[test]
    fn test_include_exclude() {
        let mask = UserDataMask::empty().include(UserDataMask::NAME | UserDataMask::EMAIL);
        assert!(mask.contains(UserDataMask::NAME));
        assert!(mask.contains(UserDataMask::EMAIL));
        let mask = mask.exclude(UserDataMask::NAME);
        assert!(!mask.contains(UserDataMask::NAME));
    }

    #[test]
    fn test_bit_ops() {
        let a = UserDataMask::NAME | UserDataMask::EMAIL;
        let b = UserDataMask::EMAIL | UserDataMask::PICTURE;
        assert_eq!((a & b), UserDataMask::EMAIL);
        assert_eq!(
            (a | b),
            UserDataMask::NAME | UserDataMask::EMAIL | UserDataMask::PICTURE
        );
        assert_eq!((a ^ b), UserDataMask::NAME | UserDataMask::PICTURE);
        assert_eq!((!UserDataMask::empty()), UserDataMask::all());
    }

    #[cfg(feature = "json")]
    #[test]
    fn test_serialization_json_number() {
        let mask = UserDataMask::from_bits(0b1010);
        let json = serde_json::to_string(&mask).unwrap();
        assert_eq!(json, "10");
        let back: UserDataMask = serde_json::from_str(&json).unwrap();
        assert_eq!(back, mask);
    }

    #[cfg(feature = "json")]
    #[test]
    fn test_serialization_json_hex() {
        let mask = UserDataMask::from_bits(0xABCD);
        let json = serde_json::to_string(&mask).unwrap();
        let back: UserDataMask = serde_json::from_str(&json).unwrap();
        assert_eq!(back, mask);
    }

    #[cfg(feature = "json")]
    #[test]
    fn test_serialization_json_string() {
        let mask = UserDataMask::from_bits(42);
        let json = serde_json::to_string(&mask).unwrap();
        let back: UserDataMask = serde_json::from_str(&json).unwrap();
        assert_eq!(back, mask);
    }

    #[test]
    fn test_serialization_messagepack() {
        let mask = UserDataMask::BASIC;
        let bytes = mask.encode_to_bytes().unwrap();
        let back = UserDataMask::decode(bytes).unwrap();
        assert_eq!(mask, back);
    }

    #[test]
    fn test_formatting() {
        let mask = UserDataMask::from_bits(0b1010_0101);
        assert_eq!(format!("{}", mask), "10100101");
        assert_eq!(format!("{:#b}", mask), "0b10100101");
        assert_eq!(format!("{:016b}", mask), "0000000010100101");
        assert_eq!(format!("{:x}", mask), "a5");
        assert_eq!(format!("{:X}", mask), "A5");
    }

    #[test]
    fn test_predefined_combinations() {
        assert!(UserDataMask::BASIC.contains(UserDataMask::NAME));
        assert!(UserDataMask::BASIC.contains(UserDataMask::EMAIL));
        assert!(UserDataMask::BASIC.contains(UserDataMask::PICTURE));
        assert!(!UserDataMask::BASIC.contains(UserDataMask::PHONE));
    }
}
