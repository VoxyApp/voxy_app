//! OAuth2 client domain model.

use chrono::{DateTime, Utc};
use lib_protocol::{
    PermMask,
    identifiers::{ClientId, IdUuid, TenantId, UserId},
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
    pub created_by: Option<UserId>,

    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Client {
    /// True if this client can be used to authorize.
    pub fn is_usable(&self) -> bool {
        self.is_active
    }

    /// True if `uri` is in the whitelist of redirect URIs.
    pub fn allows_redirect_uri(&self, uri: &str) -> bool {
        self.redirect_uris.iter().any(|u| u == uri)
    }
}
