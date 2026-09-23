use std::collections::HashSet;

use crate::db::converters;
use chrono::{DateTime, Utc};
use lib_sqlx::macros::{AsDomain, Repo};

use crate::domain::User;
use lib_protocol::{
    Flags, Region, TrustLevel,
    identifiers::{IdUuid, TenantId, UserId},
    uuid,
};

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo, AsDomain)]
#[table("users")]
#[pk(tenant_id, id)]
#[domain(crate::domain::User)]
pub struct DbUser {
    #[domain(convert = "converters::tenant_id_convert")]
    pub tenant_id: i64,
    #[repo(returning)]
    #[domain(convert = "converters::user_id_convert")]
    pub id: uuid::Uuid,
    #[unique]
    #[domain]
    pub username: String,
    #[domain(convert = "converters::vec_to_set_converter")]
    pub emails: Vec<String>,
    #[domain(convert = "converters::vec_to_set_converter")]
    pub roles: Vec<String>,

    #[index]
    #[domain(convert = "converters::region_convert")]
    pub region: i16,
    #[domain(convert = "converters::trust_level_convert")]
    pub trust_level: i16,
    #[domain(convert = "converters::flags_convert")]
    pub flags: i32,
    #[domain]
    pub is_active: bool,
    #[domain]
    pub is_deleted: bool,

    pub pwd_hash: Option<String>,
    pub pwd_salt: Option<uuid::Uuid>,

    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
    pub deleted_at: Option<chrono::DateTime<chrono::Utc>>,
    pub deleted_by: Option<uuid::Uuid>,
}

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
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
