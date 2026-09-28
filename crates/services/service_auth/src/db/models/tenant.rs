use lib_protocol::identifiers::{TenantId, UserId};
use lib_sqlx::macros::Repo;

// =============================================================
// Домен
// =============================================================

#[derive(Debug, Clone)]
pub struct TenantInit {
    pub id: TenantId,
    pub subdomain: String,
    pub name: String,
    pub is_deleted: bool,
}

// =============================================================
// Полная строка (INSERT/RETURNING)
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("tenants")]
#[pk(id)]
pub struct DbTenant {
    #[repo(returning)]
    #[db_type(TenantId)]
    pub id: i64,

    #[unique]
    pub subdomain: String,

    pub name: String,

    #[db_type(UserId)]
    pub owner_id: Option<lib_protocol::uuid::Uuid>,

    pub is_deleted: bool,
}

// =============================================================
// Проекция: init-загрузка (subdomain → TenantId)
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("tenants")]
#[repo(partial, domain(TenantInit))]
#[pk(id)]
pub struct DbTenantInit {
    #[domain]
    #[db_type(TenantId)]
    pub id: i64,

    #[domain]
    #[unique]
    pub subdomain: String,

    #[domain]
    pub name: String,

    #[domain]
    pub is_deleted: bool,
}

// =============================================================
// Dev-зеркало
// =============================================================

#[cfg(feature = "dev")]
#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("tenants")]
#[pk(id)]
pub struct DbTenantDev {
    #[db_type(TenantId)]
    pub id: i64,
    #[unique]
    pub subdomain: String,
    pub name: String,
    #[db_type(UserId)]
    pub owner_id: Option<lib_protocol::uuid::Uuid>,
    pub is_deleted: bool,
}
