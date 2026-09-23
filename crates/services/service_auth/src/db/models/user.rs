use chrono::{DateTime, Utc};
use lib_sqlx::macros::Repo;
use sqlx::FromRow;

use crate::domain::User;
use lib_protocol::{
    Flags, Region, TrustLevel,
    identifiers::{IdUuid, TenantId, UserId},
    uuid,
};

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("users")]
#[pk(tenant_id, id)]
pub struct DbUser {
    pub tenant_id: i64,
    pub id: uuid::Uuid,
    #[unique]
    pub username: String,
    pub emails: Vec<String>,
    pub pwd_hash: Option<String>,
    pub pwd_salt: Option<uuid::Uuid>,
    pub roles: Vec<String>,
    #[index]
    pub region: i16,
    pub trust_level: i16,
    pub flags: i32,
    pub is_active: bool,
    pub is_deleted: bool,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
    pub deleted_at: Option<chrono::DateTime<chrono::Utc>>,
    pub deleted_by: Option<uuid::Uuid>,
}

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("users")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbUserPartial {
    pub tenant_id: i64,
    pub id: uuid::Uuid,
    #[unique]
    pub username: String,
    pub emails: Vec<String>,
    pub pwd_hash: Option<String>,
    pub pwd_salt: Option<uuid::Uuid>,
}
