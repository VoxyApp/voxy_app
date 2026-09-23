use crate::db::converters;
use lib_protocol::uuid;
use lib_sqlx::macros::{AsDomain, Repo};

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo, AsDomain)]
#[table("tenants")]
#[pk(id)]
#[domain(crate::domain::Tenant)]
pub struct DbTenant {
    #[repo(returning)]
    #[domain(convert = "converters::tenant_id_convert")]
    pub id: i64,
    #[unique]
    #[domain]
    pub subdomain: String,
    #[domain]
    pub name: String,
    #[domain(convert = "converters::user_id_convert_option")]
    pub owner_id: Option<lib_protocol::uuid::Uuid>,
    #[domain]
    pub is_deleted: bool,

    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
}
