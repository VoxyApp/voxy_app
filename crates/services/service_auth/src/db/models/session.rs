use crate::db::converters;
use lib_sqlx::macros::{AsDomain, Repo};

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo, AsDomain)]
#[table("sessions")]
#[pk(tenant_id, id)]
#[domain(crate::domain::Session)]
pub struct DbSession {
    #[domain(convert = "converters::tenant_id_convert")]
    pub tenant_id: i64,
    #[repo(returning)]
    #[domain(convert = "converters::session_id_convert")]
    pub id: lib_protocol::uuid::Uuid,
    #[index]
    #[domain(convert = "converters::user_id_convert_option")]
    pub user_id: Option<lib_protocol::uuid::Uuid>,
    #[index]
    #[domain(convert = "converters::client_id_convert")]
    pub client_id: lib_protocol::uuid::Uuid,
    #[sqlx_type("[u8; 32]")]
    pub refresh_hash: [u8; 32],

    #[index]
    #[domain(convert = "converters::region_convert")]
    pub region: i16,
    #[domain(convert = "converters::trust_level_convert")]
    pub trust_level: i16,
    #[domain(convert = "converters::flags_convert")]
    pub flags: i32,

    #[sqlx_type("[u8; 16]")]
    #[domain(convert = "converters::perm_mask_convert")]
    pub perms: [u8; 16],

    #[domain]
    pub ip_address: Option<String>,
    #[domain]
    pub user_agent: Option<String>,
    #[domain]
    pub rotation_count: i32,
    #[domain]
    pub is_revoked: bool,
    #[domain]
    pub expires_at: chrono::DateTime<chrono::Utc>,
    #[domain]
    pub last_activity: chrono::DateTime<chrono::Utc>,

    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
}
