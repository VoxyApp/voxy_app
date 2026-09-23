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
}
