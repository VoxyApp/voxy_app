//! Shared application state.
//!
//! Паттерн 1-в-1 со старого `lib_web/src/state.rs`:
//! - трейт `AppState` — базовый интерфейс (mm / ks / tenants)
//! - `FromRef<AppState>` для каждого под-сервиса, чтобы можно было
//!   писать `State<UserService>`, `State<Arc<KeyStore>>`, etc.
//!   в хендлерах и middleware.
//! - сам `AppState` (структура) реализует трейт `AppState`.

use std::sync::Arc;

use axum::extract::FromRef;
use grapple_db::redis::Client as RedisClient;
use grapple_pwd::Hasher;
use lib_common::clients::ClientsCache;
use lib_common::tenants::TenantCache;
use lib_crypto::sym::StateCrypto;
use lib_sqlx::sqlx::PgPool;
use lib_token::keystore::KeyStore;

use crate::error::Result;
use crate::service_config;
use crate::services::{ClientService, OAuth2Service, SessionService, TokenService, UserService};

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
// AppState trait — базовый интерфейс, 1-в-1 как старый
// =============================================================

/// Базовый трейт состояния. Всё, что реализует — обязано уметь отдать
/// `Arc<KeyStore>`, `TenantCache` и `PgPool` (в старом был `ModelManager`).
pub trait AppStateTrait: Clone + Send + Sync + 'static {
    fn key_store(&self) -> &Arc<KeyStore>;
    fn tenants_cache(&self) -> &TenantCache;
    fn db(&self) -> &PgPool;
    fn redis(&self) -> &Arc<RedisClient>;
}

// =============================================================
// AppState — конкретная структура
// =============================================================

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub redis: Arc<RedisClient>,
    pub ks: Arc<KeyStore>,
    pub crypto: Arc<StateCrypto>,
    pub tenants: TenantCache,
    pub clients_cache: ClientsCache,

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
        clients_cache: ClientsCache,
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
            clients_cache,
            users,
            clients,
            sessions,
            tokens,
            oauth2,
        })
    }
}

impl AppStateTrait for AppState {
    fn key_store(&self) -> &Arc<KeyStore> {
        &self.ks
    }

    fn tenants_cache(&self) -> &TenantCache {
        &self.tenants
    }

    fn db(&self) -> &PgPool {
        &self.db
    }

    fn redis(&self) -> &Arc<RedisClient> {
        &self.redis
    }
}

// =============================================================
// FromRef<AppState> для под-сервисов
//
// Это позволяет в хендлерах и middleware писать:
//   State(ks): State<Arc<KeyStore>>
//   State(tenants): State<TenantCache>
//   State(users): State<Arc<UserService>>
//   ...
// с S = AppState.
// =============================================================

impl FromRef<AppState> for Arc<KeyStore> {
    fn from_ref(state: &AppState) -> Self {
        state.ks.clone()
    }
}

impl FromRef<AppState> for TenantCache {
    fn from_ref(state: &AppState) -> Self {
        state.tenants.clone()
    }
}

impl FromRef<AppState> for Arc<RedisClient> {
    fn from_ref(state: &AppState) -> Self {
        state.redis.clone()
    }
}

impl FromRef<AppState> for Arc<StateCrypto> {
    fn from_ref(state: &AppState) -> Self {
        state.crypto.clone()
    }
}

impl FromRef<AppState> for ClientsCache {
    fn from_ref(state: &AppState) -> Self {
        state.clients_cache.clone()
    }
}

impl FromRef<AppState> for Arc<UserService> {
    fn from_ref(state: &AppState) -> Self {
        state.users.clone()
    }
}

impl FromRef<AppState> for Arc<ClientService> {
    fn from_ref(state: &AppState) -> Self {
        state.clients.clone()
    }
}

impl FromRef<AppState> for Arc<SessionService> {
    fn from_ref(state: &AppState) -> Self {
        state.sessions.clone()
    }
}

impl FromRef<AppState> for Arc<TokenService> {
    fn from_ref(state: &AppState) -> Self {
        state.tokens.clone()
    }
}

impl FromRef<AppState> for Arc<OAuth2Service> {
    fn from_ref(state: &AppState) -> Self {
        state.oauth2.clone()
    }
}
