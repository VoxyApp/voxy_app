use lib_sqlx::{AsDb, TryFromDb};
use serde_repr::{Deserialize_repr, Serialize_repr};

use crate::define_enum_with_values;

define_enum_with_values! {
    #[derive(Default)]
    pub enum TrustLevel {
        unknown_error: UnknownTrustLevel
        repr: u8;

        /// гость, только чтение публичного
        Guest = 0 => "guest",
        /// обычный участник сервера
        Member = 50 => "member",
        #[default]
        /// обычный пользователь (базовые права)
        User = 100 => "user",
        /// администратор сервера
        TenantAdmin = 200 => "tenant_admin",
        /// суперпользователь (системный)
        SuperUser = 255 => "super_user",
    }
}

impl PartialOrd for TrustLevel {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        (*self as u8).partial_cmp(&(*other as u8))
    }
}

#[derive(Debug)]
pub struct TrustLevelError;

impl std::error::Error for TrustLevelError {}
impl std::fmt::Display for TrustLevelError {
    #[inline(always)]
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TrustLevelError")
    }
}

impl AsDb<i16> for TrustLevel {
    #[inline(always)]
    fn as_db(self) -> i16 {
        self as i16
    }
}

impl TryFromDb<i16> for TrustLevel {
    type Error = TrustLevelError;

    #[inline(always)]
    fn try_from_db(value: i16) -> Result<Self, Self::Error> {
        Self::try_from(value as u8).map_err(|_| TrustLevelError)
    }
}

impl TrustLevel {
    pub fn can_manage_server(&self) -> bool {
        *self >= Self::TenantAdmin
    }

    pub fn can_manage_users(&self) -> bool {
        *self >= Self::TenantAdmin
    }

    pub fn can_create_content(&self) -> bool {
        *self >= Self::User
    }
}
