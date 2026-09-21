use serde_repr::{Deserialize_repr, Serialize_repr};

#[derive(
    Clone, Copy, Debug, Serialize_repr, Deserialize_repr, PartialEq, Eq, PartialOrd, Default,
)]
#[repr(u8)]
pub enum TrustLevel {
    /// гость, только чтение публичного
    Guest = 0,
    /// обычный участник сервера
    Member = 50,
    #[default]
    /// обычный пользователь (базовые права)
    User = 100,
    /// администратор сервера
    TenantAdmin = 200,
    /// суперпользователь (системный)
    SuperUser = 255,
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
