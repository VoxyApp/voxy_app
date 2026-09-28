use lib_protocol::{
    PermMask,
    identifiers::{RoleId, TenantId, UserId},
    uuid,
};
use lib_sqlx::macros::Repo;

// =============================================================
// Домен
// =============================================================

#[derive(Debug, Clone)]
pub struct RolePerms {
    pub tenant_id: TenantId,
    pub id: RoleId,
    pub perms: PermMask,
}

// =============================================================
// Полная строка (INSERT/RETURNING)
// =============================================================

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

    #[repo(update_skip)]
    #[db_type(UserId)]
    pub created_by: uuid::Uuid,
}

// =============================================================
// Проекция: только perms (агрегация ролей)
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("roles")]
#[repo(partial, domain(RolePerms))]
#[pk(tenant_id, id)]
pub struct DbRolePerms {
    #[domain]
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[domain]
    #[db_type(RoleId)]
    pub id: uuid::Uuid,

    #[domain]
    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],
}

// =============================================================
// Dev-зеркало
// =============================================================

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
