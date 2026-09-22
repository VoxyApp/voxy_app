//! Role domain model.

use chrono::{DateTime, Utc};
use lib_protocol::{
    PermMask,
    identifiers::{TenantId, UserId},
};

#[derive(Debug, Clone)]
pub struct Role {
    pub tenant_id: TenantId,
    pub title: String,
    pub description: Option<String>,
    pub perms: PermMask,

    /// Who created this role. Always known.
    pub created_by: UserId,
    pub created_at: DateTime<Utc>,

    /// Who last updated. `None` = never updated since creation.
    pub updated_by: Option<UserId>,
    /// When last updated. `None` = never updated since creation.
    pub updated_at: Option<DateTime<Utc>>,
}

impl Role {
    pub fn has_perms(&self, required: PermMask) -> bool {
        self.perms.has_all_mask(required)
    }

    pub fn has_any_perm(&self, required: PermMask) -> bool {
        self.perms.has_any_mask(required)
    }

    /// True if the role was updated after creation.
    pub fn was_updated(&self) -> bool {
        self.updated_at.is_some()
    }
}
