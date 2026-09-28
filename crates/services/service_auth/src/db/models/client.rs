use lib_protocol::{
    PermMask,
    identifiers::{ClientId, TenantId, UserId},
    uuid,
};
use lib_sqlx::macros::Repo;

// =============================================================
// Домены
// =============================================================

/// Проекция клиента для `/authorize`.
#[derive(Debug, Clone)]
pub struct ClientAuthorize {
    pub tenant_id: TenantId,
    pub id: ClientId,
    pub is_active: bool,
    pub redirect_uris: Vec<String>,
    pub require_consent: bool,
    pub perms: PermMask,
}

/// Проекция клиента для `/token`.
///
/// Содержит секреты — используйте аккуратно.
#[derive(Debug, Clone)]
pub struct ClientToken {
    pub tenant_id: TenantId,
    pub id: ClientId,
    pub is_active: bool,
    pub is_private: bool,
    pub secret_hash: Option<String>,
    pub secret_salt: Option<uuid::Uuid>,
    pub perms: PermMask,
    pub require_consent: bool,
}

// =============================================================
// Полная строка (INSERT/RETURNING)
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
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

    #[repo(update_skip)]
    #[db_type(UserId)]
    pub created_by: uuid::Uuid,
}

// =============================================================
// Проекция: authorize
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("clients")]
#[repo(partial, domain(ClientAuthorize))]
#[pk(tenant_id, id)]
pub struct DbClientAuthorize {
    #[domain]
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[domain]
    #[db_type(ClientId)]
    pub id: uuid::Uuid,

    #[domain]
    pub is_active: bool,

    #[domain]
    pub redirect_uris: Vec<String>,

    #[domain]
    pub require_consent: bool,

    #[domain]
    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],
}

// =============================================================
// Проекция: token
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("clients")]
#[repo(partial, domain(ClientToken))]
#[pk(tenant_id, id)]
pub struct DbClientToken {
    #[domain]
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[domain]
    #[db_type(ClientId)]
    pub id: uuid::Uuid,

    #[domain]
    pub is_active: bool,

    #[domain]
    pub is_private: bool,

    #[domain]
    pub secret_hash: Option<String>,

    #[domain]
    pub secret_salt: Option<uuid::Uuid>,

    #[domain]
    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],

    #[domain]
    pub require_consent: bool,
}

// =============================================================
// Проекция: точечный update секрета
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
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

// =============================================================
// Dev-зеркало
// =============================================================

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
