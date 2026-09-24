use lib_protocol::{identifiers::IdUuid, uuid};
use lib_sqlx::macros::Repo;

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("user_roles")]
#[pk(tenant_id, user_id, role_id)]
pub struct DbUserRole {
    pub tenant_id: i64,
    pub user_id: uuid::Uuid,
    pub role_id: uuid::Uuid,

    pub created_at: chrono::DateTime<chrono::Utc>,
    pub created_by: uuid::Uuid,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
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
    pub tenant_id: i64,
    #[index]
    pub user_id: uuid::Uuid,
    pub role_id: uuid::Uuid,
}
