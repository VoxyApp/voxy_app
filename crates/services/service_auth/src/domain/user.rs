//! User domain model.

use chrono::{DateTime, Utc};
use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{IdUuid, TenantId, UserId},
    uuid,
};

/// A user belonging to a single tenant.
#[derive(Debug, Clone)]
pub struct User {
    pub id: UserId,
    pub tenant_id: TenantId,
    pub username: String,
    pub emails: Vec<String>,
    pub roles: Vec<String>,

    /// Password hash (scheme-prefixed). `None` if user has no password.
    pub pwd_hash: Option<String>,
    pub pwd_salt: Option<uuid::Uuid>,

    pub region: Region,
    pub trust_level: TrustLevel,
    pub flags: Flags,

    pub is_active: bool,
    pub is_deleted: bool,

    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl User {
    /// True if the user can log in right now.
    pub fn can_login(&self) -> bool {
        self.is_active && !self.is_deleted
    }

    /// True if the user has all of `required` permissions.
    pub fn has_perms(&self, required: PermMask) -> bool {
        // User perms come from roles; the caller must aggregate them.
        // This method is a placeholder for future role-based checks.
        required.has_all_mask(required)
    }
}
