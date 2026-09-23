use crate::db::converters;
use chrono::{DateTime, Utc};
use lib_protocol::{
    PermMask,
    identifiers::{IdUuid, TenantId, UserId},
    uuid,
};
use lib_sqlx::macros::{AsDomain, Repo};

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo, AsDomain)]
#[domain(crate::domain::Role)]
#[table("roles")]
#[pk(tenant_id, title)]
pub struct DbRole {
    #[domain(convert = "converters::tenant_id_convert")]
    pub tenant_id: i64,
    #[domain]
    pub title: String,
    #[domain]
    pub description: Option<String>,
    #[sqlx_type("[u8; 16]")]
    #[domain(convert = "converters::perm_mask_convert")]
    pub perms: [u8; 16],

    pub created_at: chrono::DateTime<chrono::Utc>,
    pub created_by: lib_protocol::uuid::Uuid,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
    pub updated_by: Option<lib_protocol::uuid::Uuid>,
}
