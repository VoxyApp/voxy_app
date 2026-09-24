use grapple_pwd::Hasher;
use grapple_utils::envs;
use lib_crypto::StateCrypto;
use lib_protocol::identifiers::{IdUuid, KeyId, TenantId, UserId};
use lib_protocol::{Flags, Region, TrustLevel, uuid};
use lib_sqlx::macros::Repo;
use lib_token::keystore::{KeyFile, KeyStore, KeyStoreConfig};
use service_auth::db::models::{role::DbRole, tenant::DbTenant, user::DbUser};
use service_auth::state::{AppState, Hashers};
use service_auth::web::init;
use service_auth::{Error, Result, db, demo, web};
use service_auth::{ServiceConfig, service_config};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::signal;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();

    let config = service_config();
    tracing::info!("configuration loaded: {:#?}", config);

    // ---- DB ----
    let pool = db::build_pool(&config).await?;
    db::reset::reset_if_requested(&pool).await?;
    db::run_migrations(&pool).await?;

    // ---- Redis ----
    let redis = Arc::new(grapple_db::redis::Client::default().await?);
    tracing::info!("✅ Redis ready");

    // ---- KeyStore ----
    let ks = Arc::new(init::init_keystore().await?);
    tracing::info!("🔑 KeyStore ready");

    // ---- Caches ----
    let tenants = init::init_tenants(&pool).await?;
    let allowed_clients = init::init_clients(&pool, &redis).await?;

    // ---- Crypto ----
    let crypto = StateCrypto::random();
    tracing::info!(engine = crypto.engine_name(), "🔒 StateCrypto ready");

    // ---- AppState ----
    let state = AppState::new(pool, redis, ks, crypto, tenants, allowed_clients)?;

    // ---- Server ----
    let app = web::build_router(state);

    let listener = TcpListener::bind(&config.BIND_ADDRESS).await?;
    tracing::info!("🚀 listening on {}", listener.local_addr()?);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .unwrap();

    tracing::info!("👋 shutdown complete");

    Ok(())
}

pub async fn init_keystore() -> Result<KeyStore> {
    let ks_config = KeyStoreConfig {
        keys: vec![
            (
                service_auth::consts::key_id::ACCESS,
                KeyFile::new()
                    .with_private_raw("keys/access_token.key")
                    .with_public_raw("keys/access_token.pub"),
            ),
            (
                service_auth::consts::key_id::REFRESH,
                KeyFile::new()
                    .with_private_raw("keys/refresh_token.key")
                    .with_public_raw("keys/refresh_token.pub"),
            ),
            (
                service_auth::consts::key_id::ID,
                KeyFile::new()
                    .with_private_raw("keys/id_token.key")
                    .with_public_raw("keys/id_token.pub"),
            ),
            (
                service_auth::consts::key_id::TMP,
                KeyFile::new()
                    .with_private_raw("keys/tmp_token.key")
                    .with_public_raw("keys/tmp_token.pub"),
            ),
        ],
    };

    Ok(KeyStore::from_config(ks_config).await?)
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new("service_auth=debug,lib_token=debug,lib_protocol=debug,sqlx=warn")
    });

    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_target(true))
        .init();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => tracing::info!("received Ctrl+C"),
        _ = terminate => tracing::info!("received SIGTERM"),
    }

    tokio::time::sleep(Duration::from_millis(50)).await;
}
