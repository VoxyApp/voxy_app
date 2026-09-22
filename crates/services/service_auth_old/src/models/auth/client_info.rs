use crate::config::service_config;
use chrono::Utc;
use grapple_pwd::{Hasher, SchemeStatus};
use lib_web::auth::errors::TokenError;
use lib_web::auth::ClientSecret;
use lib_web::protocol::bytes::Bytes;
use lib_web::protocol::identifiers::{ClientId, IdUuid, TenantId, UserId};
use lib_web::protocol::PermMask;
use lib_web::{
    core::db::scylla::{
        charybdis,
        macros::charybdis_model,
        types::{Blob, Boolean, Frozen, Set, Text, Timestamp},
    },
    protocol::uuid::Uuid,
};
use lib_web::{Error, Result};
use std::collections::HashSet;
use std::sync::OnceLock;

static HASHER: OnceLock<Hasher> = OnceLock::new();

fn get_hasher() -> &'static Hasher {
    HASHER.get_or_init(|| Hasher::new(&service_config().CLIENT_SECRET_HASH_SCHEME, "client_secret"))
}

macro_rules! secret_management {
    {} => {
        #[allow(unused)]
        pub async fn update_secret(&mut self, secret: &ClientSecret) -> Result<()> {
            let hasher = get_hasher();

            let content = grapple_pwd::ContentToHash::with_random_salt(Bytes::copy_from_slice(secret.as_bytes()));
            let salt = content.salt;
            let secret_hashed = hasher.hash(content).await?;

            self.secret_hash = Some(secret_hashed.into());
            self.secret_salt = salt;

            Ok(())
        }

        #[allow(unused)]
        pub async fn validate_secret(&mut self, secret: &ClientSecret) -> Result<SchemeStatus> {
            let secret_hash = self
                .secret_hash
                .as_deref()
                .ok_or_else(|| Error::OAuth2(TokenError::ClientSecretNotSet.into()))?;

            let content = grapple_pwd::ContentToHash {
                content: Bytes::copy_from_slice(secret.as_bytes()),
                salt: self.secret_salt,
            };

            let hasher = get_hasher();
            Ok(hasher.validate(content, secret_hash).await?)
        }
    };
}

#[charybdis_model(
    table_name = clientinfo,
    partition_keys = [id, tenant_id],
    clustering_keys = [],

    global_secondary_indexes = [is_active, developer_id, tenant_id],
    local_secondary_indexes = [],
)]
#[derive(Debug, Clone)]
pub struct ClientInfo {
    /// Client id
    pub id: Frozen<ClientId>,
    /// Tenant (organization) that owns this client
    pub tenant_id: Frozen<TenantId>,
    /// Client can store client_secret securely
    pub is_private: Boolean,

    /// Client Secret hash in format `#scheme#hash`
    pub secret_hash: Option<Text>,
    /// Client Secret salt. Optional, since salt could contains in `client_secret_hash`
    pub secret_salt: Option<Uuid>,

    /// Application name
    pub app_name: Text,
    /// Application descreption
    pub description: Option<Text>,
    /// Base URL for service communication (for service clients)
    pub base_url: Option<Text>,
    /// Website URL for end-user applications (for user clients)
    pub website_url: Option<Text>,
    /// Allowed redirection uris
    pub redirection_uris: Set<Blob>,
    /// Allowed subdomains
    pub allowed_subdomains: Set<Blob>,
    /// Permissions
    pub perms: Uuid,
    /// Is need to show confirmation form after successfull authorization
    pub require_consent: Boolean,

    /// Developer id
    pub developer_id: Frozen<UserId>,
    /// Is client_id allowed to use
    pub is_active: Boolean,

    /// Creator id
    pub cid: UserId,
    /// Creation time
    pub ctime: Timestamp,

    /// Modifier id
    pub mid: UserId,
    /// Modifying time
    pub mtime: Timestamp,
}

impl Default for ClientInfo {
    fn default() -> Self {
        let now = Utc::now();

        Self {
            id: Default::default(),
            is_private: false,
            secret_hash: None,
            secret_salt: None,
            app_name: Default::default(),
            description: None,
            base_url: None,
            website_url: None,
            perms: Uuid::nil(),
            redirection_uris: HashSet::new(),
            require_consent: true,
            developer_id: UserId::from_u128(0),
            is_active: false,
            cid: UserId::from_u128(0),
            ctime: now,
            mid: UserId::from_u128(0),
            mtime: now,
            tenant_id: TenantId::SERVICE,
            allowed_subdomains: HashSet::new(),
        }
    }
}

impl ClientInfo {
    pub fn new(client_id: ClientId, app_name: &str) -> Self {
        Self {
            id: client_id,
            app_name: app_name.into(),

            ..Default::default()
        }
    }

    secret_management!();
}

partial_client_info!(
    ClientInfoToken,
    id,
    tenant_id,
    developer_id,
    is_private,
    is_active,
    allowed_subdomains,
    perms,
    secret_hash,
    secret_salt
);

impl ClientInfoToken {
    secret_management!();
}

partial_client_info!(
    ClientInfoValidate,
    developer_id,
    id,
    is_active,
    tenant_id,
    perms
);

impl ClientInfoToken {
    pub fn perms_mask(&self) -> PermMask {
        PermMask(self.perms.as_u128())
    }

    pub fn is_subdomain_allowed(&self, subdomain: &str) -> bool {
        if self.allowed_subdomains.is_empty() {
            return true; // если не указаны, любой разрешен
        }
        self.allowed_subdomains.contains(subdomain.as_bytes())
    }
}

partial_client_info!(
    ClientInfoAuthorize,
    id,
    tenant_id,
    developer_id,
    redirection_uris,
    allowed_subdomains,
    perms,
    is_active,
    require_consent
);

impl ClientInfoAuthorize {
    pub fn perms_mask(&self) -> PermMask {
        PermMask(self.perms.as_u128())
    }

    pub fn is_redirect_uri_allowed(&self, uri: &str) -> bool {
        self.redirection_uris.contains(uri.as_bytes())
    }

    pub fn is_subdomain_allowed(&self, subdomain: &str) -> bool {
        if self.allowed_subdomains.is_empty() {
            return true;
        }
        self.allowed_subdomains.contains(subdomain.as_bytes())
    }
}
