use lib_common::runtime::tokio;
use lib_crypto::StateCrypto;
use lib_crypto::SymKey;
use lib_utils::time::Duration;
use service_auth::init;
use service_auth::service_config;
use service_auth::state::AppState;
use service_auth::{Result, db, web};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::signal;

const SYM_KEY: &[u8; 32] = &[0_u8; 32];

#[tokio::main]
async fn main() -> Result<()> {
    init::init_tracing();

    let config = service_config();
    tracing::info!("configuration loaded: {:#?}", config);

    // ---- DB ----
    let pool = db::build_pool(&config).await?;
    db::reset::reset_if_requested(&pool).await?;
    db::run_migrations(&pool).await?;
    db::seed::seed_dev_db(&pool).await?;

    // ---- Redis ----
    let redis = Arc::new(grapple_db::redis::Client::default().await?);
    tracing::info!("✅ Redis ready");

    // ---- Common passwords ----
    let common_passwords =
        web::passwords::load_common_passwords(&config.PWD_COMMON_FILENAME).await?;
    web::passwords::init_common_passwords(common_passwords);

    // ---- KeyStore ----
    let ks = Arc::new(init::init_keystore(&config.KEYS_FOLDER).await?);
    tracing::info!("🔑 KeyStore ready");

    // ---- Caches ----
    let tenants = init::init_tenants(&pool).await?;
    let allowed_clients = init::init_clients(&pool).await?;

    // ---- Crypto ----
    let key = SymKey::from_slice(SYM_KEY)?;
    let crypto = StateCrypto::with_key(&key);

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

async fn shutdown_signal() {
    let ctrl_c = async {
        // let mut s = String::new();
        // tokio::io::stdin().read_to_string(&mut s).await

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
