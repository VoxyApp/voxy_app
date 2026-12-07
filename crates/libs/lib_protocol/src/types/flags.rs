use lib_sqlx::{AsDb, FromDb};
use serde::{Deserialize, Serialize};

#[derive(lib_codec::MessagePack)]
#[messagepack(transparent)]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[repr(transparent)]
pub struct Flags(pub u16);

impl FromDb<i32> for Flags {
    #[inline(always)]
    fn from_db(value: i32) -> Self {
        Self(value as u16)
    }
}

impl AsDb<i32> for Flags {
    #[inline(always)]
    fn as_db(self) -> i32 {
        self.0 as i32
    }
}

impl Flags {
    // Базовые флаги
    pub const MFA_VERIFIED: Self = Self(1 << 0);
    pub const DEVICE_TRUSTED: Self = Self(1 << 1);
    pub const EMAIL_VERIFIED: Self = Self(1 << 2);
    pub const PHONE_VERIFIED: Self = Self(1 << 3);

    // Сессионные флаги
    pub const SESSION_FRESH: Self = Self(1 << 4);
    pub const SESSION_PERSISTENT: Self = Self(1 << 5);

    // Дополнительные (до 16 флагов)
    pub const API_ACCESS: Self = Self(1 << 6);
    pub const WEB_ACCESS: Self = Self(1 << 7);

    pub const fn has(&self, flag: Self) -> bool {
        (self.0 & flag.0) != 0
    }

    pub const fn set(&mut self, flag: Self) {
        self.0 |= flag.0;
    }

    pub const fn remove(&mut self, flag: Self) {
        self.0 &= !flag.0;
    }
}
