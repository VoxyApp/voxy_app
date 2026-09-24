use lib_protocol::{
    identifiers::{IdUuid, TenantId},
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
    pub tenant_id: i64,
    #[repo(returning)]
    pub id: uuid::Uuid,
    #[sqlx_type("[u8; 16]")]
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
    pub developer_id: Option<uuid::Uuid>,
    pub secret_hash: Option<String>,
    pub secret_salt: Option<uuid::Uuid>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub created_by: uuid::Uuid,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
    pub updated_by: Option<uuid::Uuid>,
}

// =============================================================
// Проекция: authorize (/authorize flow)
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("clients")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbClientAuthorize {
    pub tenant_id: i64,
    pub id: uuid::Uuid,
    pub is_active: bool,
    pub redirect_uris: Vec<String>,
    pub require_consent: bool,
    #[sqlx_type("[u8; 16]")]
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
    pub tenant_id: i64,
    pub id: uuid::Uuid,
    pub is_active: bool,
    pub is_private: bool,
    pub secret_hash: Option<String>,
    pub secret_salt: Option<uuid::Uuid>,
    #[sqlx_type("[u8; 16]")]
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
    pub tenant_id: i64,
    pub id: uuid::Uuid,
    pub secret_hash: Option<String>,
    pub secret_salt: Option<uuid::Uuid>,
}
