use lib_protocol::{
    identifiers::{RoleId, TenantId, UserId},
    uuid,
};
use lib_sqlx::macros::Repo;

// =============================================================
// Домен
// =============================================================

#[derive(Debug, Clone)]
pub struct UserRoleRef {
    pub tenant_id: TenantId,
    pub user_id: UserId,
    pub role_id: RoleId,
}

// =============================================================
// Полная строка
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("user_roles")]
#[pk(tenant_id, user_id, role_id)]
pub struct DbUserRole {
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[index]
    #[db_type(UserId)]
    pub user_id: uuid::Uuid,

    #[db_type(RoleId)]
    pub role_id: uuid::Uuid,

    #[repo(update_skip)]
    #[db_type(UserId)]
    pub created_by: uuid::Uuid,
}

// =============================================================
// Проекция: только role_id (агрегация ролей юзера)
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("user_roles")]
#[repo(partial, domain(UserRoleRef))]
#[pk(tenant_id, user_id, role_id)]
pub struct DbUserRoleId {
    #[domain]
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[domain]
    #[index]
    #[db_type(UserId)]
    pub user_id: uuid::Uuid,

    #[domain]
    #[db_type(RoleId)]
    pub role_id: uuid::Uuid,
}

// =============================================================
// Dev-зеркало
// =============================================================

#[cfg(feature = "dev")]
#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("user_roles")]
#[pk(tenant_id, user_id, role_id)]
pub struct DbUserRoleIdDev {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[index]
    #[db_type(UserId)]
    pub user_id: uuid::Uuid,
    #[db_type(RoleId)]
    pub role_id: uuid::Uuid,
    #[db_type(UserId)]
    pub created_by: uuid::Uuid,
}
