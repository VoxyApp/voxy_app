//! Crate configuration.
//!
//! All values are loaded from environment variables (see `.cargo/config.toml`).
//! Config is a plain struct — no global statics. It's cloned into `AppState`.

//! Crate config
//!
//! Global, immutable config loaded once at startup. Access via `service_config()`
//! anywhere in the codebase — it returns a `&'static` reference, so no clones
//! and no allocations on the hot path.

use grapple_utils::envs::{Result, get, get_parse};
use lib_protocol::uuid::Uuid;
use std::sync::OnceLock;
use lib_utils::time::Duration;

/// Returns the global, immutable `ServiceConfig`.
///
/// Panics on first call if any required env variable is missing.
/// This is intentional: config errors are unrecoverable at runtime.
pub fn service_config() -> &'static ServiceConfig {
    static INSTANCE: OnceLock<ServiceConfig> = OnceLock::new();

    INSTANCE.get_or_init(|| {
        ServiceConfig::load_from_env()
            .unwrap_or_else(|ex| panic!("FATAL - WHOLE LOADING CONF - Cause: {ex:?}"))
    })
}

#[allow(non_snake_case)]
#[derive(Debug, Clone)]
pub struct ServiceConfig {
    // ---------------------------------------------------------------
    // Database (PostgreSQL via sqlx)
    // ---------------------------------------------------------------
    pub POSTGRES_DATABASE_URL: String,
    pub DB_MAX_CONNECTIONS: u32,
    pub DB_MIN_CONNECTIONS: u32,
    pub DB_ACQUIRE_TIMEOUT: Duration,

    // ---------------------------------------------------------------
    // HTTP / OAuth2
    // ---------------------------------------------------------------
    pub BIND_ADDRESS: String,
    pub ISSUER_URL: String,
    pub ISSUER_UUID: Uuid,

    // ---------------------------------------------------------------
    // Filesystem
    // ---------------------------------------------------------------
    pub WEB_FOLDER: String,
    pub PWD_COMMON_FILENAME: String,
    pub KEYS_FOLDER: String,

    // ---------------------------------------------------------------
    // Password & secret hashing
    // ---------------------------------------------------------------
    pub CLIENT_SECRET_HASH_SCHEME: String,
    pub PWD_HASH_SCHEME: String,

    // ---------------------------------------------------------------
    // Token lifetimes
    // ---------------------------------------------------------------
    pub SESSION_EXP_DURATION_SEC: u64,
    pub ACCESS_TOKEN_DURATION_SEC: u64,
    pub REFRESH_TOKEN_DURATION_SEC: u64,
    pub ID_TOKEN_DURATION_SEC: u64,
    pub CODE_DURATION_SEC: u64,
}

impl ServiceConfig {
    pub fn load_from_env() -> Result<ServiceConfig> {
        Ok(ServiceConfig {
            // ---- Database ----
            POSTGRES_DATABASE_URL: get("POSTGRES_DATABASE_URL")?,
            DB_MAX_CONNECTIONS: get_parse("DB_MAX_CONNECTIONS").unwrap_or(20),
            DB_MIN_CONNECTIONS: get_parse("DB_MIN_CONNECTIONS").unwrap_or(5),
            DB_ACQUIRE_TIMEOUT: Duration::from_secs(
                get_parse("DB_ACQUIRE_TIMEOUT_SEC").unwrap_or(3),
            ),

            // ---- HTTP / OAuth2 ----
            BIND_ADDRESS: get("BIND_ADDRESS").unwrap_or_else(|_| "0.0.0.0:8001".into()),
            ISSUER_URL: get("ISSUER_URL").unwrap_or_else(|_| "http://localhost:8001".into()),
            ISSUER_UUID: get_parse("ISSUER_UUID")?,

            // ---- Filesystem ----
            WEB_FOLDER: get("WEB_FOLDER")?,
            PWD_COMMON_FILENAME: get("PWD_COMMON_FILENAME")?,
            KEYS_FOLDER: get("KEYS_FOLDER").unwrap_or_else(|_| "./keys".into()),

            // ---- Hashing ----
            CLIENT_SECRET_HASH_SCHEME: get("CLIENT_SECRET_HASH_SCHEME")?,
            PWD_HASH_SCHEME: get("PWD_HASH_SCHEME")?,

            // ---- Token lifetimes ----
            SESSION_EXP_DURATION_SEC: get_parse("SESSION_EXP_DURATION_SEC")?,
            ACCESS_TOKEN_DURATION_SEC: get_parse("ACCESS_TOKEN_DURATION_SEC")?,
            REFRESH_TOKEN_DURATION_SEC: get_parse("REFRESH_TOKEN_DURATION_SEC")?,
            ID_TOKEN_DURATION_SEC: get_parse("ID_TOKEN_DURATION_SEC")?,
            CODE_DURATION_SEC: get_parse("CODE_DURATION_SEC").unwrap_or(60),
        })
    }
}
