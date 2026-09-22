use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::domain::User;
use lib_protocol::{
    Flags, Region, TrustLevel,
    identifiers::{IdUuid, TenantId, UserId},
    uuid,
};

#[derive(Debug, Clone, FromRow)]
pub struct DbUser {
    pub id: uuid::Uuid,
    pub tenant_id: i64,
    pub username: String,
    pub emails: Vec<String>,
    pub pwd_hash: Option<String>,
    pub pwd_salt: Option<uuid::Uuid>,
    pub roles: Vec<String>,
    pub region: i16,
    pub trust_level: i16,
    pub flags: i32,
    pub is_active: bool,
    pub is_deleted: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: Option<DateTime<Utc>>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub deleted_by: Option<uuid::Uuid>,
}

impl From<DbUser> for User {
    fn from(row: DbUser) -> Self {
        User {
            id: UserId::from_uuid(row.id),
            tenant_id: TenantId::new(row.tenant_id as u32),
            username: row.username,
            emails: row.emails,
            roles: row.roles,
            pwd_hash: row.pwd_hash,
            pwd_salt: row.pwd_salt,
            region: Region::try_from(row.region as u8).unwrap_or_default(),
            trust_level: TrustLevel::try_from(row.trust_level as u8).unwrap_or_default(),
            flags: Flags(row.flags as u16),
            is_active: row.is_active,
            is_deleted: row.is_deleted,
            created_at: row.created_at,
            updated_at: row.updated_at,
            deleted_at: row.deleted_at,
            deleted_by: row.deleted_by.map(UserId::from_uuid),
        }
    }
}
