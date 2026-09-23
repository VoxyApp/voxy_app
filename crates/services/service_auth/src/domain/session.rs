//! Session domain model.

use chrono::{DateTime, Utc};
use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{ClientId, IdUuid, SessionId, TenantId, UserId},
};

#[derive(Debug, Clone)]
pub struct Session {
    pub id: SessionId,
    pub tenant_id: TenantId,
    pub user_id: Option<UserId>,
    pub client_id: ClientId,

    pub region: Region,
    pub trust_level: TrustLevel,
    pub flags: Flags,
    pub perms: PermMask,

    pub ip_address: Option<String>,
    pub user_agent: Option<String>,

    pub rotation_count: i32,
    pub is_revoked: bool,

    pub expires_at: DateTime<Utc>,
    pub last_activity: DateTime<Utc>,
}
