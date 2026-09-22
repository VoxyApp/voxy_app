use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::domain::Role;
use lib_protocol::{
    PermMask,
    identifiers::{IdUuid, TenantId, UserId},
    uuid,
};

#[derive(Debug, Clone, FromRow)]
pub struct DbRole {
    pub tenant_id: i64,
    pub title: String,
    pub description: Option<String>,
    pub perms: [u8; 16],

    pub created_by: uuid::Uuid,
    pub created_at: DateTime<Utc>,

    pub updated_by: Option<uuid::Uuid>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl From<DbRole> for Role {
    fn from(row: DbRole) -> Self {
        Role {
            tenant_id: TenantId::new(row.tenant_id as u32),
            title: row.title,
            description: row.description,
            perms: PermMask::from_bytes(row.perms),
            created_by: UserId::from_uuid(row.created_by),
            created_at: row.created_at,
            updated_by: row.updated_by.map(UserId::from_uuid),
            updated_at: row.updated_at,
        }
    }
}
