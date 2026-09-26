use lib_protocol::uuid;
use lib_sqlx::macros::Repo;

// =============================================================
// Core model
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("sessions")]
#[pk(tenant_id, id)]
pub struct DbSession {
    pub tenant_id: i64,
    pub id: uuid::Uuid,
    #[index]
    pub user_id: Option<uuid::Uuid>,
    #[index]
    pub client_id: uuid::Uuid,
    #[sqlx_type("[u8; 32]")]
    pub refresh_hash: [u8; 32],
    #[index]
    pub region: i16,
    pub trust_level: i16,
    pub flags: i32,
    #[sqlx_type("[u8; 16]")]
    pub perms: [u8; 16],
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
    pub rotation_count: i32,
    pub is_revoked: bool,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    pub last_activity: chrono::DateTime<chrono::Utc>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
}

// =============================================================
// Projection: refresh-flow — читаем всё нужное для валидации
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("sessions")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbSessionRefreshCheck {
    pub tenant_id: i64,
    pub id: uuid::Uuid,
    pub user_id: Option<uuid::Uuid>,
    #[index]
    pub client_id: uuid::Uuid,
    #[sqlx_type("[u8; 32]")]
    pub refresh_hash: [u8; 32],
    pub is_revoked: bool,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    pub rotation_count: i32,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

// =============================================================
// Projection: refresh-flow — один UPDATE, меняет всё, что
// меняется при refresh. Не трогает ip/ua/perms/client_id.
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("sessions")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbSessionRefreshUpdate {
    pub tenant_id: i64,
    pub id: uuid::Uuid,
    #[sqlx_type("[u8; 32]")]
    pub refresh_hash: [u8; 32],
    #[sqlx_type("[u8; 16]")]
    pub perms: [u8; 16],
    pub rotation_count: i32,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    pub last_activity: chrono::DateTime<chrono::Utc>,
}

// =============================================================
// Projection: revoke
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("sessions")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbSessionRevoke {
    pub tenant_id: i64,
    pub id: uuid::Uuid,
    pub is_revoked: bool,
    #[sqlx_type("[u8; 32]")]
    pub refresh_hash: [u8; 32],
}

// query-by-user
#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("sessions")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbSessionByUser {
    pub tenant_id: i64,
    pub id: uuid::Uuid,
    #[index]
    pub user_id: Option<uuid::Uuid>,
    pub is_revoked: bool,
}
