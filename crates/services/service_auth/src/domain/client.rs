//! OAuth2 client domain model.

use chrono::{DateTime, Utc};
use lib_protocol::{
    PermMask,
    identifiers::{ClientId, TenantId, UserId},
    uuid,
};

#[derive(Debug, Clone)]
pub struct Client {
    pub id: ClientId,
    pub tenant_id: TenantId,
    pub app_name: String,
    pub description: Option<String>,
    pub base_url: Option<String>,
    pub website_url: Option<String>,

    pub redirect_uris: Vec<String>,
    pub allowed_subdomains: Vec<String>,

    pub secret_hash: Option<String>,
    pub secret_salt: Option<uuid::Uuid>,

    pub is_private: bool,
    pub require_consent: bool,
    pub is_active: bool,
    pub perms: PermMask,

    pub developer_id: Option<UserId>,

    /// Who created this client. Always known.
    pub created_by: UserId,
    pub created_at: DateTime<Utc>,

    /// Who last updated. `None` = never updated since creation.
    pub updated_by: Option<UserId>,
    /// When last updated. `None` = never updated since creation.
    pub updated_at: Option<DateTime<Utc>>,
}

impl Client {
    pub fn is_usable(&self) -> bool {
        self.is_active
    }

    pub fn allows_redirect_uri(&self, uri: &str) -> bool {
        self.redirect_uris.iter().any(|u| u == uri)
    }

    pub fn was_updated(&self) -> bool {
        self.updated_at.is_some()
    }
}
