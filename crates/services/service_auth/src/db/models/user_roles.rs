use lib_protocol::{
    identifiers::{IdUuid, RoleId, TenantId, UserId},
    uuid,
};
use lib_sqlx::macros::Repo;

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

    pub created_at: chrono::DateTime<chrono::Utc>,
    #[db_type(UserId)]
    pub created_by: uuid::Uuid,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
    #[db_type(UserId)]
    pub updated_by: Option<uuid::Uuid>,
}

// =============================================================
// Projection: role_id для юзера в тенанте
//
// Все поля — PK. UPDATE не имеет смысла (связь не редактируется,
// только add/remove), поэтому `no_update` отключает генерацию
// `update`/`SQL_UPDATE`.
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("user_roles")]
#[pk(tenant_id, user_id, role_id)]
pub struct DbUserRoleId {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[index]
    #[db_type(UserId)]
    pub user_id: uuid::Uuid,
    #[db_type(RoleId)]
    pub role_id: uuid::Uuid,
}
