use lib_protocol::{
    Flags, Region, TrustLevel,
    identifiers::{IdUuid, TenantId, UserId},
    uuid,
};
use lib_sqlx::macros::Repo;

// =============================================================
// Полная строка
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("users")]
#[pk(tenant_id, id)]
pub struct DbUser {
    pub tenant_id: i64,
    #[repo(returning)]
    pub id: uuid::Uuid,
    #[unique]
    pub username: String,
    pub emails: Vec<String>,
    #[index]
    pub region: i16,
    pub trust_level: i16,
    pub flags: i32,
    pub is_active: bool,
    pub is_deleted: bool,
    pub pwd_hash: Option<String>,
    pub pwd_salt: Option<uuid::Uuid>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
    pub deleted_at: Option<chrono::DateTime<chrono::Utc>>,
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
    pub tenant_id: i64,
    pub id: uuid::Uuid,
    #[unique]
    pub username: String,
    pub region: i16,
    pub trust_level: i16,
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
    pub tenant_id: i64,
    pub id: uuid::Uuid,
    #[unique]
    pub username: String,
    pub pwd_hash: Option<String>,
    pub pwd_salt: Option<uuid::Uuid>,
    pub is_active: bool,
    pub is_deleted: bool,
    pub region: i16,
    pub trust_level: i16,
    pub flags: i32,
}

// =============================================================
// Проекция: пароль (точечный update)
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("users")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbUserPassword {
    pub tenant_id: i64,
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
        TenantId::new(self.tenant_id as u32)
    }
    fn id(&self) -> UserId {
        UserId::from_uuid(self.id)
    }
    fn username(&self) -> &str {
        &self.username
    }
    fn region(&self) -> Region {
        Region::try_from(self.region as u8).unwrap_or(Region::Unknown)
    }
    fn trust_level(&self) -> TrustLevel {
        TrustLevel::try_from(self.trust_level as u8).unwrap_or(TrustLevel::Guest)
    }
    fn flags(&self) -> Flags {
        Flags(self.flags as u16)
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
        TenantId::new(self.tenant_id as u32)
    }
    fn id(&self) -> UserId {
        UserId::from_uuid(self.id)
    }
    fn username(&self) -> &str {
        &self.username
    }
    fn region(&self) -> Region {
        Region::try_from(self.region as u8).unwrap_or(Region::Unknown)
    }
    fn trust_level(&self) -> TrustLevel {
        TrustLevel::try_from(self.trust_level as u8).unwrap_or(TrustLevel::Guest)
    }
    fn flags(&self) -> Flags {
        Flags(self.flags as u16)
    }
    fn is_active(&self) -> bool {
        self.is_active
    }
    fn is_deleted(&self) -> bool {
        self.is_deleted
    }
}
