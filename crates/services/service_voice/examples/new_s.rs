use std::{path::Path, sync::Arc};

use lib_quic::{server::QuicServer, tls::TlsLoader};
use service_voice::{
    Error, Result,
    app::{InnerState, Service, ServiceCmdTxAsync, handle_connection},
    init, service_config,
};
use tracing::{error, info};

/// new server
#[tokio::main]
async fn main() -> Result<()> {
    let address = std::env::var("ADDRESS").unwrap_or("127.0.0.1:54321".to_string());
    tracing_subscriber::fmt().with_env_filter("info").init();
    TlsLoader::init_provider();

    // ---- KeyStore ----
    let ks = Arc::new(init::init_keystore(&service_config().KEYS_FOLDER).await?);
    tracing::info!("🔑 KeyStore ready");

    let (service, service_tx) = Service::new(1024);
    let service_handle = service.spawn();

    // 3. QUIC server
    let state = InnerState::new(service_tx, ks);
    let server_handle = tokio::spawn(async move {
        let server = QuicServer::new(
            address.parse().unwrap(),
            Path::new(".certs/cert.pem"),
            Path::new(".certs/key.pem"),
        )
        .unwrap();

        // inner_rx -> service worker

        info!("🔊 SFU listening on {}", server.local_addr().unwrap());
        if let Err(e) = server.run(handle_connection, state).await {
            error!("server error: {e}");
        }
    });

    // 4. Ждём Ctrl+D / Enter — НЕ блокируя tokio worker
    tokio::task::spawn_blocking(|| {
        let mut s = String::new();
        std::io::stdin().read_line(&mut s)
    })
    .await
    .ok();

    Ok(())
}
