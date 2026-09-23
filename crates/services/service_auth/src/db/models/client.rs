use crate::db::converters;
use lib_sqlx::{
    macros::{AsDomain, Repo},
    sqlx,
};
use std::collections::HashSet;

#[derive(Debug, Clone, sqlx::FromRow, Repo, AsDomain)]
#[table("clients")]
#[pk(tenant_id, id)]
#[domain(crate::domain::Client)]
pub struct DbClient {
    #[domain(convert = "converters::tenant_id_convert")]
    pub tenant_id: i64,

    #[repo(returning)]
    #[domain(convert = "converters::client_id_convert")]
    pub id: lib_protocol::uuid::Uuid,

    #[sqlx_type("[u8; 16]")]
    #[domain(convert = "converters::perm_mask_convert")]
    pub perms: [u8; 16],
    #[domain]
    pub is_private: bool,
    #[domain]
    pub require_consent: bool,
    #[domain]
    pub is_active: bool,
    #[domain]
    pub app_name: String,
    #[domain]
    pub description: Option<String>,
    #[domain]
    pub base_url: Option<String>,
    #[domain]
    pub website_url: Option<String>,
    #[domain(convert = "converters::vec_to_set_converter")]
    pub redirect_uris: Vec<String>,
    #[domain(convert = "converters::vec_to_set_converter")]
    pub allowed_subdomains: Vec<String>,

    #[domain(convert = "converters::user_id_convert_option")]
    pub developer_id: Option<lib_protocol::uuid::Uuid>,

    pub secret_hash: Option<String>,
    pub secret_salt: Option<lib_protocol::uuid::Uuid>,

    pub created_at: chrono::DateTime<chrono::Utc>,
    pub created_by: lib_protocol::uuid::Uuid,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
    pub updated_by: Option<lib_protocol::uuid::Uuid>,
}

impl DbClient {
    pub fn allows_redirect_uri(&self, redirect_uri: &str) -> bool {
        self.redirect_uris.iter().any(|v| v == redirect_uri)
    }
}
