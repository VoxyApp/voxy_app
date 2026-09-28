use lib_protocol::{
    Flags, Region, TrustLevel,
    identifiers::{TenantId, UserId},
    uuid,
};
use lib_sqlx::macros::Repo;

// =============================================================
// Домены
// =============================================================

/// Идентичность юзера — общий домен для всех «читающих» проекций.
///
/// Используется `DbUserValidate` и `DbUserLogin` — обе структуры
/// генерируют `impl From<...> for UserIdentity`.
///
/// **Никогда не содержит паролей.** `pwd_hash`/`pwd_salt` остаются
/// в `DbUserLogin` и не помечаются `#[domain]`.
#[derive(Debug, Clone)]
pub struct UserIdentity {
    pub tenant_id: TenantId,
    pub id: UserId,
    pub username: String,
    pub region: Region,
    pub trust_level: TrustLevel,
    pub flags: Flags,
    pub is_active: bool,
    pub is_deleted: bool,
}

// =============================================================
// Полная строка (INSERT/RETURNING)
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("users")]
#[pk(tenant_id, id)]
pub struct DbUser {
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[repo(returning)]
    #[db_type(UserId)]
    pub id: uuid::Uuid,

    #[unique]
    pub username: String,
    pub emails: Vec<String>,

    #[index]
    #[db_type(Region, safe)]
    pub region: i16,

    #[db_type(TrustLevel, safe)]
    pub trust_level: i16,

    #[db_type(Flags)]
    pub flags: i32,

    pub is_active: bool,
    pub is_deleted: bool,
    pub pwd_hash: Option<String>,
    pub pwd_salt: Option<uuid::Uuid>,
}

// =============================================================
// Проекция: валидация по id (session flow)
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("users")]
#[repo(partial, domain(UserIdentity))]
#[pk(tenant_id, id)]
pub struct DbUserValidate {
    #[domain]
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[domain]
    #[db_type(UserId)]
    pub id: uuid::Uuid,

    #[domain]
    #[unique]
    pub username: String,

    #[domain]
    #[index]
    #[db_type(Region, safe)]
    pub region: i16,

    #[domain]
    #[db_type(TrustLevel, safe)]
    pub trust_level: i16,

    #[domain]
    #[db_type(Flags)]
    pub flags: i32,

    #[domain]
    pub is_active: bool,

    #[domain]
    pub is_deleted: bool,
}

// =============================================================
// Проекция: логин (credentials flow)
//
// pwd_hash/pwd_salt НЕ помечены #[domain] — в UserIdentity не идут,
// но доступны через `find_by_username_raw` → `DbUserLogin`.
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("users")]
#[repo(partial, domain(UserIdentity))]
#[pk(tenant_id, id)]
pub struct DbUserLogin {
    #[domain]
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[domain]
    #[db_type(UserId)]
    pub id: uuid::Uuid,

    #[domain]
    #[unique]
    pub username: String,

    #[domain]
    #[index]
    #[db_type(Region, safe)]
    pub region: i16,

    #[domain]
    #[db_type(TrustLevel, safe)]
    pub trust_level: i16,

    #[domain]
    #[db_type(Flags)]
    pub flags: i32,

    #[domain]
    pub is_active: bool,

    #[domain]
    pub is_deleted: bool,

    // секреты — остаются в DbUserLogin
    pub pwd_hash: Option<String>,
    pub pwd_salt: Option<uuid::Uuid>,
}

// =============================================================
// Проекция: пароль (точечный update)
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("users")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbUserPassword {
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[db_type(UserId)]
    pub id: uuid::Uuid,

    pub pwd_hash: Option<String>,
    pub pwd_salt: Option<uuid::Uuid>,
}

#[cfg(feature = "dev")]
#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("users")]
#[pk(tenant_id, id)]
pub struct DbUserDev {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[db_type(UserId)]
    pub id: uuid::Uuid,
    #[unique]
    pub username: String,
    pub emails: Vec<String>,
    #[index]
    #[db_type(Region, safe)]
    pub region: i16,
    #[db_type(TrustLevel, safe)]
    pub trust_level: i16,
    #[db_type(Flags)]
    pub flags: i32,
    pub is_active: bool,
    pub is_deleted: bool,
    pub pwd_hash: Option<String>,
    pub pwd_salt: Option<uuid::Uuid>,
    #[db_type(UserId)]
    pub deleted_by: Option<uuid::Uuid>,
}
