//! User domain model.

use std::collections::HashSet;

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
    pub emails: HashSet<String>,
    pub roles: HashSet<String>,
    pub region: Region,
    pub trust_level: TrustLevel,
    pub flags: Flags,
    pub is_active: bool,
    pub is_deleted: bool,
}
