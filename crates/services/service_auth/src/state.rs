//! Shared application state.

use std::sync::Arc;

use grapple_db::redis::Client as RedisClient;
use grapple_pwd::Hasher;
use lib_crypto::sym::StateCrypto;
use lib_sqlx::sqlx::PgPool;
use lib_token::keystore::KeyStore;

use crate::error::Result;
use crate::service_config;
use crate::services::{ClientService, OAuth2Service, SessionService, TokenService, UserService};
use crate::web::{AllowedClients, TenantCache};

// =============================================================
// Hashers
// =============================================================

#[derive(Clone)]
pub struct Hashers {
    pub pwd: Arc<Hasher>,
    pub client_secret: Arc<Hasher>,
}

impl Hashers {
    pub fn from_config() -> Result<Self> {
        let cfg = service_config();

        Ok(Self {
            pwd: Arc::new(Hasher::new(&cfg.PWD_HASH_SCHEME, "pwd")),
            client_secret: Arc::new(Hasher::new(&cfg.CLIENT_SECRET_HASH_SCHEME, "client_secret")),
        })
    }

    pub fn log(&self) {
        tracing::info!(
            pwd_scheme = self.pwd.scheme_name(),
            pwd_key = self.pwd.key_id(),
            client_scheme = self.client_secret.scheme_name(),
            client_key = self.client_secret.key_id(),
            "🔐 Hashers initialized"
        );
    }
}

// =============================================================
// AppState
// =============================================================

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub redis: Arc<RedisClient>,
    pub ks: Arc<KeyStore>,
    pub crypto: Arc<StateCrypto>,
    pub tenants: TenantCache,
    pub allowed_clients: Arc<AllowedClients>,

    pub users: Arc<UserService>,
    pub clients: Arc<ClientService>,
    pub sessions: Arc<SessionService>,
    pub tokens: Arc<TokenService>,
    pub oauth2: Arc<OAuth2Service>,
}

impl AppState {
    pub fn new(
        db: PgPool,
        redis: Arc<RedisClient>,
        ks: Arc<KeyStore>,
        crypto: Arc<StateCrypto>,
        tenants: TenantCache,
        allowed_clients: Arc<AllowedClients>,
    ) -> Result<Self> {
        let hashers = Hashers::from_config()?;
        hashers.log();

        let users = Arc::new(UserService::new(db.clone(), hashers.pwd.clone()));
        let clients = Arc::new(ClientService::new(
            db.clone(),
            hashers.client_secret.clone(),
        ));
        let sessions = Arc::new(SessionService::new(db.clone()));
        let tokens = Arc::new(TokenService::new(ks.clone()));
        let oauth2 = Arc::new(OAuth2Service::new(
            users.clone(),
            clients.clone(),
            sessions.clone(),
            tokens.clone(),
            redis.clone(),
            crypto.clone(),
        ));

        Ok(Self {
            db,
            redis,
            ks,
            crypto,
            tenants,
            allowed_clients,
            users,
            clients,
            sessions,
            tokens,
            oauth2,
        })
    }
}
