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

    #[repo(returning)]
    #[db_type(RoleId)]
    pub id: uuid::Uuid,

    #[unique]
    pub title: String,
    pub description: Option<String>,

    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],

    // --- audit ---
    #[repo(audit)]
    pub created_at: DateTime<Utc>,

    // created_by задаётся при INSERT, никогда не меняется
    #[repo(update_skip)]
    #[db_type(UserId)]
    pub created_by: uuid::Uuid,

    #[repo(audit)]
    pub updated_at: Option<DateTime<Utc>>,

    // updated_by меняется при UPDATE (insert не задаёт)
    #[repo(insert_skip)]
    #[db_type(UserId)]
    pub updated_by: Option<uuid::Uuid>,
}

// =============================================================
// Проекция: только perms (для агрегации ролей)
// =============================================================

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
