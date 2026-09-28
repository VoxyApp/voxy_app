use lib_protocol::{
    Flags, Region, TrustLevel,
    identifiers::{IdUuid, TenantId, UserId},
    uuid,
};
use lib_sqlx::{TryFromDb, core::FromDb, macros::Repo};

// =============================================================
// Полная строка
// =============================================================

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

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("users")]
#[pk(tenant_id, id)]
pub struct DbUser {
    #[db_type(TenantId)]
    pub tenant_id: i64,

    /// Генерируется БД, возвращается через RETURNING.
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

    // --- audit: полностью управляются триггерами БД ---
    #[repo(audit)]
    pub created_at: chrono::DateTime<chrono::Utc>,

    #[repo(audit)]
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,

    // --- soft-delete: заполняются приложением при soft-delete ---
    #[repo(insert_skip)]
    pub deleted_at: Option<chrono::DateTime<chrono::Utc>>,

    #[repo(insert_skip)]
    #[db_type(UserId)]
    pub deleted_by: Option<uuid::Uuid>,
}

// =============================================================
// Проекция: валидация по id (session flow) — без pwd_hash/pwd_salt/emails/audit
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("users")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbUserValidate {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[db_type(UserId)]
    pub id: uuid::Uuid,
    #[unique]
    pub username: String,
    #[index]
    #[db_type(Region, safe)]
    pub region: i16,
    #[db_type(TrustLevel, safe)]
    pub trust_level: i16,
    #[db_type(Flags)]
    pub flags: i32,
    pub is_active: bool,
    pub is_deleted: bool,
}

// =============================================================
// Проекция: логин (credentials flow) — с pwd_hash/pwd_salt
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("users")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbUserLogin {
    #[db_type(TenantId)]
    pub tenant_id: i64,
    #[db_type(UserId)]
    pub id: uuid::Uuid,
    #[unique]
    pub username: String,
    pub pwd_hash: Option<String>,
    pub pwd_salt: Option<uuid::Uuid>,
    pub is_active: bool,
    pub is_deleted: bool,
    #[index]
    #[db_type(Region, safe)]
    pub region: i16,
    #[db_type(TrustLevel, safe)]
    pub trust_level: i16,
    #[db_type(Flags)]
    pub flags: i32,
}

// =============================================================
// Проекция: пароль (точечный update) — только pwd_hash/pwd_salt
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

// =============================================================
// Трейт: общий интерфейс над проекциями юзера
// =============================================================

pub trait UserRow {
    fn tenant_id(&self) -> TenantId;
    fn id(&self) -> UserId;
    fn username(&self) -> &str;
    fn region(&self) -> Region;
    fn trust_level(&self) -> TrustLevel;
    fn flags(&self) -> Flags;
    fn is_active(&self) -> bool;
    fn is_deleted(&self) -> bool;
}

impl UserRow for DbUserValidate {
    fn tenant_id(&self) -> TenantId {
        self.tenant_id()
    }
    fn id(&self) -> UserId {
        self.id()
    }
    fn username(&self) -> &str {
        &self.username
    }
    fn region(&self) -> Region {
        Region::try_from_db(self.region).unwrap_or_default()
    }
    fn trust_level(&self) -> TrustLevel {
        TrustLevel::try_from_db(self.trust_level).unwrap_or_default()
    }
    fn flags(&self) -> Flags {
        self.flags()
    }
    fn is_active(&self) -> bool {
        self.is_active
    }
    fn is_deleted(&self) -> bool {
        self.is_deleted
    }
}

impl UserRow for DbUserLogin {
    fn tenant_id(&self) -> TenantId {
        self.tenant_id()
    }
    fn id(&self) -> UserId {
        self.id()
    }
    fn username(&self) -> &str {
        &self.username
    }
    fn region(&self) -> Region {
        Region::try_from_db(self.region).unwrap_or_default()
    }
    fn trust_level(&self) -> TrustLevel {
        TrustLevel::try_from_db(self.trust_level).unwrap_or_default()
    }
    fn flags(&self) -> Flags {
        self.flags()
    }
    fn is_active(&self) -> bool {
        self.is_active
    }
    fn is_deleted(&self) -> bool {
        self.is_deleted
    }
}
