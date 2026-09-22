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

    /// SHA-256 of the refresh token secret (not the secret itself).
    pub refresh_hash: [u8; 32],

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
    pub created_at: DateTime<Utc>,
    /// `None` if the session was never updated since creation.
    pub updated_at: Option<DateTime<Utc>>,
}

impl Session {
    pub fn is_expired(&self, now: DateTime<Utc>) -> bool {
        now >= self.expires_at
    }

    pub fn is_valid(&self, now: DateTime<Utc>) -> bool {
        !self.is_revoked && !self.is_expired(now)
    }

    pub fn was_updated(&self) -> bool {
        self.updated_at.is_some()
    }

    /// Returns how many seconds until expiry (may be negative if expired).
    pub fn ttl_seconds(&self, now: DateTime<Utc>) -> i64 {
        (self.expires_at - now).num_seconds()
    }
}
