use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::domain::Session;
use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{ClientId, IdUuid, SessionId, TenantId, UserId},
    uuid,
};

#[derive(Debug, Clone, FromRow)]
pub struct DbSession {
    pub id: uuid::Uuid,
    pub tenant_id: i64,
    pub user_id: Option<uuid::Uuid>,
    pub client_id: uuid::Uuid,
    pub refresh_hash: [u8; 32],
    pub region: i16,
    pub trust_level: i16,
    pub flags: i32,
    pub perms: [u8; 16],
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
    pub rotation_count: i32,
    pub is_revoked: bool,
    pub expires_at: DateTime<Utc>,
    pub last_activity: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl From<DbSession> for Session {
    fn from(row: DbSession) -> Self {
        Session {
            id: SessionId::from_uuid(row.id),
            tenant_id: TenantId::new(row.tenant_id as u32),
            user_id: row.user_id.map(UserId::from_uuid),
            client_id: ClientId::from_uuid(row.client_id),
            refresh_hash: row.refresh_hash,
            region: Region::try_from(row.region as u8).unwrap_or_default(),
            trust_level: TrustLevel::try_from(row.trust_level as u8).unwrap_or_default(),
            flags: Flags(row.flags as u16),
            perms: PermMask::from_bytes(row.perms),
            ip_address: row.ip_address,
            user_agent: row.user_agent,
            rotation_count: row.rotation_count,
            is_revoked: row.is_revoked,
            expires_at: row.expires_at,
            last_activity: row.last_activity,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}
