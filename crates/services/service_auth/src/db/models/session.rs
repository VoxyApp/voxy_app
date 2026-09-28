use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{ClientId, SessionId, TenantId, UserId},
    uuid,
};
use lib_sqlx::macros::Repo;

// =============================================================
// Core model
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("sessions")]
#[pk(tenant_id, id)]
pub struct DbSession {
    #[db_type(TenantId)]
    pub tenant_id: i64,

    /// Session id задаётся приложением (`SessionId::now_v7()`), не БД.
    /// Поэтому **без** `#[repo(returning)]`.
    #[db_type(SessionId)]
    pub id: uuid::Uuid,

    #[index]
    #[db_type(UserId)]
    pub user_id: Option<uuid::Uuid>,

    #[index]
    #[db_type(ClientId)]
    pub client_id: uuid::Uuid,

    #[sqlx_type("[u8; 32]")]
    pub refresh_hash: [u8; 32],

    #[index]
    #[db_type(Region, safe)]
    pub region: i16,

    #[db_type(TrustLevel, safe)]
    pub trust_level: i16,

    #[db_type(Flags)]
    pub flags: i32,

    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],

    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
    pub rotation_count: i32,
    pub is_revoked: bool,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    pub last_activity: chrono::DateTime<chrono::Utc>,

    // --- audit ---
    #[repo(audit)]
    pub created_at: chrono::DateTime<chrono::Utc>,

    #[repo(audit)]
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
}

// =============================================================
// Проекция: refresh-flow — читаем всё нужное для валидации
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("sessions")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbSessionRefreshCheck {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[db_type(SessionId)]
    pub id: uuid::Uuid,
    #[db_type(UserId)]
    pub user_id: Option<uuid::Uuid>,
    #[index]
    #[db_type(ClientId)]
    pub client_id: uuid::Uuid,
    #[sqlx_type("[u8; 32]")]
    pub refresh_hash: [u8; 32],
    pub is_revoked: bool,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    pub rotation_count: i32,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

// =============================================================
// Проекция: refresh-flow — один UPDATE, меняет всё, что
// меняется при refresh. Не трогает ip/ua/perms/client_id.
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("sessions")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbSessionRefreshUpdate {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[db_type(SessionId)]
    pub id: uuid::Uuid,
    #[sqlx_type("[u8; 32]")]
    pub refresh_hash: [u8; 32],
    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],
    pub rotation_count: i32,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    pub last_activity: chrono::DateTime<chrono::Utc>,
}

// =============================================================
// Проекция: revoke
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("sessions")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbSessionRevoke {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[db_type(SessionId)]
    pub id: uuid::Uuid,
    pub is_revoked: bool,
    #[sqlx_type("[u8; 32]")]
    pub refresh_hash: [u8; 32],
}

// =============================================================
// Проекция: query-by-user
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("sessions")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbSessionByUser {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[db_type(SessionId)]
    pub id: uuid::Uuid,
    #[index]
    #[db_type(UserId)]
    pub user_id: Option<uuid::Uuid>,
    pub is_revoked: bool,
}
