use lib_sqlx::macros::Repo;

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("sessions")]
#[pk(tenant_id, id)]
pub struct DbSession {
    pub tenant_id: i64,
    pub id: lib_protocol::uuid::Uuid,
    #[index]
    pub user_id: Option<lib_protocol::uuid::Uuid>,
    #[index]
    pub client_id: lib_protocol::uuid::Uuid,
    #[sqlx_type("[u8; 32]")]
    pub refresh_hash: [u8; 32],
    pub region: i16,
    pub trust_level: i16,
    pub flags: i32,
    #[sqlx_type("[u8; 16]")]
    pub perms: [u8; 16],
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
    pub rotation_count: i32,
    pub is_revoked: bool,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    pub last_activity: chrono::DateTime<chrono::Utc>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
}
