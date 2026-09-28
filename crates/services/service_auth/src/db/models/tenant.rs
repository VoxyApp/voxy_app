use crate::db::converters;
use lib_protocol::{
    identifiers::{TenantId, UserId},
    uuid,
};
use lib_sqlx::macros::Repo;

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

    // --- audit ---
    #[repo(audit)]
    pub created_at: chrono::DateTime<chrono::Utc>,

    #[repo(audit)]
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
}

// =============================================================
// Проекция: только PK + subdomain + name (для init_tenants)
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("tenants")]
#[repo(partial)]
#[pk(id)]
pub struct DbTenantInit {
    #[db_type(TenantId)]
    pub id: i64,
    #[unique]
    pub subdomain: String,
    pub name: String,
    pub is_deleted: bool,
}

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("tenants")]
#[pk(id)]
#[cfg(feature = "dev")]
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
