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

// =============================================================
// Полная строка: M:N-связь юзер-роль.
//
// Все не-PK поля — audit/update_skip: связь не редактируется,
// только добавляется/удаляется. `update` не генерируется.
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

    // --- audit ---
    #[repo(audit)]
    pub created_at: chrono::DateTime<chrono::Utc>,

    // created_by задаётся при INSERT, не меняется
    #[repo(update_skip)]
    #[db_type(UserId)]
    pub created_by: uuid::Uuid,

    #[repo(audit)]
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,

    // updated_by для M:N-связи не меняется — связь не редактируется
    #[repo(audit)]
    #[db_type(UserId)]
    pub updated_by: Option<uuid::Uuid>,
}

// =============================================================
// Проекция: только role_id для юзера в тенанте.
//
// Все поля — PK. INSERT через эту проекцию валиден, но не нужен —
// вставка идёт через DbUserRole (с audit-полями). INSERT через
// DbUserRoleId потенциально полезен для быстрого bulk-insert.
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
