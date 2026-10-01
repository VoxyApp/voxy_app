use lib_protocol::crypto::StateCrypto;
use service_messages::{Error, Result};
use service_messages::{init, service_config};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::signal;

#[tokio::main]
async fn main() -> Result<()> {
    init::init_tracing();

    let config = service_config();
    tracing::info!("configuration loaded: {:#?}", config);

    // ---- DB ----
    // let pool = db::build_pool(&config).await?;
    // db::reset::reset_if_requested(&pool).await?;
    // db::run_migrations(&pool).await?;
    // db::seed::seed_dev_db(&pool).await?;

    // ---- Redis ----
    let redis = Arc::new(grapple_db::redis::Client::default().await?);
    tracing::info!("✅ Redis ready");

    // ---- KeyStore ----
    let ks = Arc::new(init::init_keystore(&config.KEYS_FOLDER).await?);
    tracing::info!("🔑 KeyStore ready");

    // ---- Caches ----

    // ---- Crypto ----
    let crypto = StateCrypto::random();
    tracing::info!(engine = crypto.engine_name(), "🔒 StateCrypto ready");

    // ---- AppState ----
    // let state = AppState::new(pool, redis, ks, crypto, tenants, allowed_clients)?;

    // ---- Server ----
    // TODO: start quic server

    shutdown_signal().await;

    tracing::info!("👋 shutdown complete");

    Ok(())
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
