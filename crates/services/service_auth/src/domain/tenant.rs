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
    pub updated_at: DateTime<Utc>,
}

impl Tenant {
    pub fn is_platform(&self) -> bool {
        self.id.is_service()
    }
}
