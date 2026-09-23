use chrono::{DateTime, Utc};
use lib_protocol::{
    PermMask,
    identifiers::{IdUuid, TenantId, UserId},
    uuid,
};
use lib_sqlx::macros::{AsDomain, Repo};
use sqlx::FromRow;

#[derive(Debug)]
pub struct Role {
    pub tenant_id: TenantId,
    pub role: String,
    pub description: Option<String>,
    pub perms: PermMask,
}

const fn tenant_id_convert(value: i64) -> TenantId {
    TenantId::new(value as u32)
}

const fn perm_mask_convert(value: [u8; 16]) -> PermMask {
    PermMask::from_bytes(value)
}

#[derive(Debug, Clone, sqlx::FromRow, Repo, AsDomain)]
#[domain(Role)]
#[table("roles")]
#[pk(tenant_id, title)]
pub struct DbRole {
    #[domain(convert = "tenant_id_convert")]
    pub tenant_id: i64,
    #[domain(rename = "role")]
    pub title: String,
    #[domain]
    pub description: Option<String>,
    #[sqlx_type("[u8; 16]")]
    #[domain(convert = "perm_mask_convert")]
    pub perms: [u8; 16],
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub created_by: lib_protocol::uuid::Uuid,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
    pub updated_by: Option<lib_protocol::uuid::Uuid>,
}
