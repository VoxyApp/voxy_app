use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::domain::Client;
use lib_protocol::{
    PermMask,
    identifiers::{ClientId, IdUuid, TenantId, UserId},
    uuid,
};

#[derive(Debug, Clone, FromRow)]
pub struct DbClient {
    pub id: uuid::Uuid,
    pub tenant_id: i64,
    pub app_name: String,
    pub description: Option<String>,
    pub base_url: Option<String>,
    pub website_url: Option<String>,
    pub redirect_uris: Vec<String>,
    pub allowed_subdomains: Vec<String>,
    pub perms: [u8; 16],
    pub secret_hash: Option<String>,
    pub secret_salt: Option<uuid::Uuid>,
    pub is_private: bool,
    pub require_consent: bool,
    pub is_active: bool,
    pub developer_id: Option<uuid::Uuid>,

    pub created_by: uuid::Uuid,
    pub created_at: DateTime<Utc>,

    pub updated_by: Option<uuid::Uuid>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl From<DbClient> for Client {
    fn from(row: DbClient) -> Self {
        Client {
            id: ClientId::from_uuid(row.id),
            tenant_id: TenantId::new(row.tenant_id as u32),
            app_name: row.app_name,
            description: row.description,
            base_url: row.base_url,
            website_url: row.website_url,
            redirect_uris: row.redirect_uris,
            allowed_subdomains: row.allowed_subdomains,
            secret_hash: row.secret_hash,
            secret_salt: row.secret_salt,
            is_private: row.is_private,
            require_consent: row.require_consent,
            is_active: row.is_active,
            perms: PermMask::from_bytes(row.perms),
            developer_id: row.developer_id.map(UserId::from_uuid),
            created_by: UserId::from_uuid(row.created_by),
            created_at: row.created_at,
            updated_by: row.updated_by.map(UserId::from_uuid),
            updated_at: row.updated_at,
        }
    }
}
