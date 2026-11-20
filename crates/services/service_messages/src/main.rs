use lib_common::runtime::tokio;
use lib_protocol::crypto::StateCrypto;
use lib_transport::StreamTransport;
use lib_transport::quic::QuicServer;
use lib_transport::quic::transport::QuicTransport;
use lib_transport::tls::TlsLoader;
use lib_utils::time::Duration;
use service_messages::Result;
use service_messages::{init, service_config};
use std::path::Path;
use std::sync::Arc;
use tokio::signal;
use tracing::info;

#[tokio::main]
async fn main() -> Result<()> {
    init::init_tracing();

    let config = service_config();
    tracing::info!("configuration loaded: {:#?}", config);

    TlsLoader::init_provider();

    // ---- DB ----
    // let pool = db::build_pool(&config).await?;
    // db::reset::reset_if_requested(&pool).await?;
    // db::run_migrations(&pool).await?;
    // db::seed::seed_dev_db(&pool).await?;

    // ---- Redis ----
    // let redis = Arc::new(grapple_db::redis::Client::default().await?);
    // tracing::info!("✅ Redis ready");

    // ---- KeyStore ----
    let _ks = Arc::new(init::init_keystore(&config.KEYS_FOLDER).await?);
    tracing::info!("🔑 KeyStore ready");

    // ---- Caches ----

    // ---- Crypto ----
    let crypto = StateCrypto::random();
    tracing::info!(engine = crypto.engine_name(), "🔒 StateCrypto ready");

    // ---- AppState ----
    // let state = AppState::new(pool, redis, ks, crypto, tenants, allowed_clients)?;

    // ---- Server ----
    let addr = "127.0.0.1:8002".parse().unwrap();
    let server = QuicServer::new(
        addr,
        Path::new("./.certs/cert.pem"),
        Path::new("./.certs/key.pem"),
    )?;

    server.run(handle_connection, ()).await?;

    tracing::info!("👋 shutdown complete");

    Ok(())
}

async fn handle_connection(transport: QuicTransport, _state: ()) -> lib_transport::Result<()> {
    info!("📡 Client connected from {:?}", transport.remote_address());

    // create control stream

    info!("👋 Client disconnected.");

    Ok(())
}

#[allow(unused)]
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
