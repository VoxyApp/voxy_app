//! User domain model.

use chrono::{DateTime, Utc};
use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{IdUuid, TenantId, UserId},
    uuid,
};

#[derive(Debug, Clone)]
pub struct User {
    pub id: UserId,
    pub tenant_id: TenantId,
    pub username: String,
    pub emails: Vec<String>,
    pub roles: Vec<String>,

    pub pwd_hash: Option<String>,
    pub pwd_salt: Option<uuid::Uuid>,

    pub region: Region,
    pub trust_level: TrustLevel,
    pub flags: Flags,

    pub is_active: bool,
    pub is_deleted: bool,

    pub created_at: DateTime<Utc>,
    /// `None` if the user was never updated since creation.
    pub updated_at: Option<DateTime<Utc>>,

    pub deleted_at: Option<DateTime<Utc>>,
    pub deleted_by: Option<UserId>,
}

impl User {
    pub fn can_login(&self) -> bool {
        self.is_active && !self.is_deleted
    }

    /// True if the user was updated after creation.
    pub fn was_updated(&self) -> bool {
        self.updated_at.is_some()
    }

    /// True if the user was soft-deleted.
    pub fn was_deleted(&self) -> bool {
        self.deleted_at.is_some()
    }
}
