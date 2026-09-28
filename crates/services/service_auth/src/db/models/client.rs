use lib_protocol::{
    PermMask,
    identifiers::{ClientId, IdUuid, TenantId, UserId},
    uuid,
};
use lib_sqlx::{macros::Repo, sqlx};

// =============================================================
// Полная строка
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("clients")]
#[pk(tenant_id, id)]
pub struct DbClient {
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[repo(returning)]
    #[db_type(ClientId)]
    pub id: uuid::Uuid,

    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],

    pub is_private: bool,
    pub require_consent: bool,
    pub is_active: bool,
    pub app_name: String,
    pub description: Option<String>,
    pub base_url: Option<String>,
    pub website_url: Option<String>,
    pub redirect_uris: Vec<String>,
    pub allowed_subdomains: Vec<String>,

    #[db_type(UserId)]
    pub developer_id: Option<uuid::Uuid>,

    pub secret_hash: Option<String>,
    pub secret_salt: Option<uuid::Uuid>,

    // --- audit ---
    #[repo(audit)]
    pub created_at: chrono::DateTime<chrono::Utc>,

    #[repo(update_skip)]
    #[db_type(UserId)]
    pub created_by: uuid::Uuid,

    #[repo(audit)]
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,

    #[repo(insert_skip)]
    #[db_type(UserId)]
    pub updated_by: Option<uuid::Uuid>,
}

#[cfg(feature = "dev")]
#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("clients")]
#[pk(tenant_id, id)]
pub struct DbClientDev {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[db_type(ClientId)]
    pub id: uuid::Uuid,
    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],
    pub is_private: bool,
    pub require_consent: bool,
    pub is_active: bool,
    pub app_name: String,
    pub description: Option<String>,
    pub base_url: Option<String>,
    pub website_url: Option<String>,
    pub redirect_uris: Vec<String>,
    pub allowed_subdomains: Vec<String>,
    #[db_type(UserId)]
    pub developer_id: Option<uuid::Uuid>,
    pub secret_hash: Option<String>,
    pub secret_salt: Option<uuid::Uuid>,
    #[db_type(UserId)]
    pub created_by: uuid::Uuid,
}

// =============================================================
// Проекция: authorize (/authorize flow)
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("clients")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbClientAuthorize {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[db_type(ClientId)]
    pub id: uuid::Uuid,
    pub is_active: bool,
    pub redirect_uris: Vec<String>,
    pub require_consent: bool,
    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],
}

// =============================================================
// Проекция: token (/token flow)
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("clients")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbClientToken {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[db_type(ClientId)]
    pub id: uuid::Uuid,
    pub is_active: bool,
    pub is_private: bool,
    pub secret_hash: Option<String>,
    pub secret_salt: Option<uuid::Uuid>,
    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],
    pub require_consent: bool,
}

// =============================================================
// Проекция: секрет (точечный update при Outdated)
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("clients")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbClientSecret {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[db_type(ClientId)]
    pub id: uuid::Uuid,
    pub secret_hash: Option<String>,
    pub secret_salt: Option<uuid::Uuid>,
}
