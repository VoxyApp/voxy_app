use crate::{Error, Result, services::ClientService};
use grapple_pwd::Hasher;
use sqlx::PgPool;
use std::sync::Arc;

use crate::{ServiceConfig, service_config, services::UserService};

#[derive(Clone)]
pub struct Hashers {
    /// User passwords. `key_id = "pwd"`, scheme = `PWD_HASH_SCHEME`.
    pub pwd: Arc<Hasher>,

    /// OAuth2 client secrets. `key_id = "client_secret"`,
    /// scheme = `CLIENT_SECRET_HASH_SCHEME`.
    pub client_secret: Arc<Hasher>,
}

impl Hashers {
    pub fn from_config() -> Result<Self> {
        let cfg = service_config();

        let pwd = Arc::new(Hasher::new(&cfg.PWD_HASH_SCHEME, "pwd"));
        let client_secret = Arc::new(Hasher::new(&cfg.CLIENT_SECRET_HASH_SCHEME, "client_secret"));

        Ok(Self { pwd, client_secret })
    }

    /// Log one line per hasher — useful at startup.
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

#[derive(Clone)]
pub struct AppState {
    db: PgPool,
    hashers: Hashers,

    users: Arc<UserService>,
    clients: Arc<ClientService>,
}

impl AppState {
    pub fn new(db: PgPool, hashers: Hashers) -> Self {
        let users = Arc::new(UserService::new(db.clone(), hashers.pwd.clone()));

        let clients = Arc::new(ClientService::new(
            db.clone(),
            hashers.client_secret.clone(),
        ));

        Self {
            db,
            hashers,
            users,
            clients,
        }
    }

    pub fn db(&self) -> &PgPool {
        &self.db
    }

    pub fn users(&self) -> &UserService {
        &self.users
    }
}
