use crate::db::converters;
use lib_protocol::uuid;
use lib_sqlx::macros::Repo;

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("tenants")]
#[pk(id)]
pub struct DbTenant {
    #[repo(returning)]
    pub id: i64,
    #[unique]
    pub subdomain: String,
    pub name: String,
    pub owner_id: Option<lib_protocol::uuid::Uuid>,
    pub is_deleted: bool,

    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
}
