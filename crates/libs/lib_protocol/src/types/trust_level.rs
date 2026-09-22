use serde_repr::{Deserialize_repr, Serialize_repr};

use crate::define_enum_with_values;

define_enum_with_values! {
    #[derive(Default)]
    pub enum TrustLevel {
        unknown_error: UnknownTrustLevel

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
