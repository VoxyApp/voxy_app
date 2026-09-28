use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{ClientId, SessionId, TenantId, UserId},
    uuid,
};
use lib_sqlx::macros::Repo;

// =============================================================
// Домены
// =============================================================

/// Ссылка на сессию юзера — для `revoke_all_except`.
#[derive(Debug, Clone)]
pub struct UserSessionRef {
    pub tenant_id: TenantId,
    pub id: SessionId,
    pub user_id: Option<UserId>,
    pub is_revoked: bool,
}

/// Проекция для refresh-flow — читаем всё нужное для валидации.
///
/// `refresh_hash` остаётся сырым `[u8; 32]` — сравнивается через
/// `ct_eq_bytes` с `SessionSecret::hash()`, доменного типа нет.
#[derive(Debug, Clone)]
pub struct SessionRefreshCheck {
    pub tenant_id: TenantId,
    pub id: SessionId,
    pub user_id: Option<UserId>,
    pub client_id: ClientId,
    pub refresh_hash: [u8; 32],
    pub is_revoked: bool,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    pub rotation_count: i32,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

// =============================================================
// Полная строка
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("sessions")]
#[pk(tenant_id, id)]
pub struct DbSession {
    #[db_type(TenantId)]
    pub tenant_id: i64,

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

    // нужен для hard-cap при refresh
    #[repo(audit)]
    pub created_at: chrono::DateTime<chrono::Utc>,
}

// =============================================================
// Проекция: refresh-check
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("sessions")]
#[repo(partial, domain(SessionRefreshCheck))]
#[pk(tenant_id, id)]
pub struct DbSessionRefreshCheck {
    #[domain]
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[domain]
    #[db_type(SessionId)]
    pub id: uuid::Uuid,

    #[domain]
    #[db_type(UserId)]
    pub user_id: Option<uuid::Uuid>,

    #[domain]
    #[index]
    #[db_type(ClientId)]
    pub client_id: uuid::Uuid,

    #[domain]
    #[sqlx_type("[u8; 32]")]
    pub refresh_hash: [u8; 32],

    #[domain]
    pub is_revoked: bool,

    #[domain]
    pub expires_at: chrono::DateTime<chrono::Utc>,

    #[domain]
    pub rotation_count: i32,

    #[domain]
    pub created_at: chrono::DateTime<chrono::Utc>,
}

// =============================================================
// Проекция: refresh-update (точечный UPDATE)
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
#[repo(partial, domain(UserSessionRef))]
#[pk(tenant_id, id)]
pub struct DbSessionByUser {
    #[domain]
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[domain]
    #[db_type(SessionId)]
    pub id: uuid::Uuid,

    #[domain]
    #[index]
    #[db_type(UserId)]
    pub user_id: Option<uuid::Uuid>,

    #[domain]
    pub is_revoked: bool,
}
