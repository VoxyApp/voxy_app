//! OAuth2 client domain model.

use std::collections::HashSet;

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

    pub redirect_uris: HashSet<String>,
    pub allowed_subdomains: HashSet<String>,

    pub is_private: bool,
    pub require_consent: bool,
    pub is_active: bool,
    pub perms: PermMask,

    pub developer_id: Option<UserId>,
}

impl Client {
    pub fn allows_redirect_uri(&self, redirect_uri: &str) -> bool {
        self.redirect_uris.contains(redirect_uri)
    }
}
