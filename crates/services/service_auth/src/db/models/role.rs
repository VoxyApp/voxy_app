use chrono::{DateTime, Utc};
use lib_sqlx::macros::Repo;
use sqlx::FromRow;

use crate::domain::Role;
use lib_protocol::{
    PermMask,
    identifiers::{IdUuid, TenantId, UserId},
    uuid,
};

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("roles")]
#[pk(tenant_id, title)]
pub struct DbRole {
    pub tenant_id: i64,
    pub title: String,
    pub description: Option<String>,
    #[sqlx_type("[u8; 16]")]
    pub perms: [u8; 16],
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub created_by: lib_protocol::uuid::Uuid,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
    pub updated_by: Option<lib_protocol::uuid::Uuid>,
}
