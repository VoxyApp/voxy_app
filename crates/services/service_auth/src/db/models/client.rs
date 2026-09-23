use lib_sqlx::macros::Repo;

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("clients")]
#[pk(tenant_id, id)]
pub struct DbClient {
    pub tenant_id: i64,
    pub id: lib_protocol::uuid::Uuid,
    pub app_name: String,
    pub description: Option<String>,
    pub base_url: Option<String>,
    pub website_url: Option<String>,
    pub redirect_uris: Vec<String>,
    pub allowed_subdomains: Vec<String>,
    #[sqlx_type("[u8; 16]")]
    pub perms: [u8; 16],
    pub secret_hash: Option<String>,
    pub secret_salt: Option<lib_protocol::uuid::Uuid>,
    pub is_private: bool,
    pub require_consent: bool,
    pub is_active: bool,
    pub developer_id: Option<lib_protocol::uuid::Uuid>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub created_by: lib_protocol::uuid::Uuid,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
    pub updated_by: Option<lib_protocol::uuid::Uuid>,
}
