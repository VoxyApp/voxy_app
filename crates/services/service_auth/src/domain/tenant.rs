//! Tenant (organization) domain model.

use chrono::{DateTime, Utc};
use lib_protocol::identifiers::{IdUuid, TenantId, UserId};

#[derive(Debug, Clone)]
pub struct Tenant {
    pub id: TenantId,
    pub subdomain: String,
    pub name: String,
    pub owner_id: Option<UserId>,
    pub is_deleted: bool,

    pub created_at: DateTime<Utc>,
    /// `None` if the tenant was never updated since creation.
    pub updated_at: Option<DateTime<Utc>>,
}

impl Tenant {
    pub fn is_platform(&self) -> bool {
        self.id.is_service()
    }

    pub fn was_updated(&self) -> bool {
        self.updated_at.is_some()
    }
}
