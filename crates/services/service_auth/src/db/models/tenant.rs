use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::domain::Tenant;
use lib_protocol::{
    identifiers::{IdUuid, TenantId},
    uuid,
};

#[derive(Debug, Clone, FromRow)]
pub struct DbTenant {
    pub id: i64,
    pub subdomain: String,
    pub name: String,
    pub owner_id: Option<uuid::Uuid>,
    pub is_deleted: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl From<DbTenant> for Tenant {
    fn from(row: DbTenant) -> Self {
        Tenant {
            id: TenantId::new(row.id as u32),
            subdomain: row.subdomain,
            name: row.name,
            owner_id: row
                .owner_id
                .map(lib_protocol::identifiers::UserId::from_uuid),
            is_deleted: row.is_deleted,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}
