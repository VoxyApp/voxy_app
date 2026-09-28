use crate::db::converters;
use chrono::{DateTime, Utc};
use lib_protocol::{
    PermMask,
    identifiers::{IdUuid, RoleId, TenantId, UserId},
    uuid,
};
use lib_sqlx::macros::Repo;

#[cfg(feature = "dev")]
#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("roles")]
#[pk(tenant_id, id)]
pub struct DbRoleDev {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[db_type(RoleId)]
    pub id: uuid::Uuid,
    #[unique]
    pub title: String,
    pub description: Option<String>,
    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],
    #[db_type(UserId)]
    pub created_by: lib_protocol::uuid::Uuid,
}

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("roles")]
#[pk(tenant_id, id)]
pub struct DbRole {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[db_type(RoleId)]
    #[repo(returning)]
    pub id: uuid::Uuid,
    #[unique]
    pub title: String,
    pub description: Option<String>,
    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],

    pub created_at: chrono::DateTime<chrono::Utc>,
    #[db_type(UserId)]
    pub created_by: lib_protocol::uuid::Uuid,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
    #[db_type(UserId)]
    pub updated_by: Option<lib_protocol::uuid::Uuid>,
}

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("roles")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbRolePerms {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[db_type(RoleId)]
    pub id: uuid::Uuid,
    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],
}
