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
}
