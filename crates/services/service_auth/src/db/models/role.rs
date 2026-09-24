use crate::db::converters;
use chrono::{DateTime, Utc};
use lib_protocol::{
    PermMask,
    identifiers::{IdUuid, TenantId, UserId},
    uuid,
};
use lib_sqlx::macros::Repo;

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("roles")]
#[pk(tenant_id, title)]
pub struct DbRole {
    pub tenant_id: i64,
    #[repo(returning)]
    pub id: uuid::Uuid,
    #[unique]
    pub title: String,
    pub description: Option<String>,
    #[sqlx_type("[u8; 16]")]
    pub perms: [u8; 16],

    pub created_at: chrono::DateTime<chrono::Utc>,
    pub created_by: lib_protocol::uuid::Uuid,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
    pub updated_by: Option<lib_protocol::uuid::Uuid>,
}

impl DbRole {
    pub const fn perms(&self) -> PermMask {
        PermMask::from_bytes(self.perms)
    }
}

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("roles")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbRolePerms {
    pub tenant_id: i64,
    pub id: uuid::Uuid,
    #[sqlx_type("[u8; 16]")]
    pub perms: [u8; 16],
}

impl DbRolePerms {
    pub const fn perms(&self) -> PermMask {
        PermMask::from_bytes(self.perms)
    }
}
