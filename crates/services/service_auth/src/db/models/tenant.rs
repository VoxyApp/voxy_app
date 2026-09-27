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

    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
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
