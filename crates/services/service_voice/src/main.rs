use std::{path::Path, sync::Arc};

use lib_quic::{server::QuicServer, tls::TlsLoader};
use service_voice::{
    Result,
    app::{InnerState, Service, ServiceCommand, handle_connection},
    init, service_config,
};
use tracing::{error, info};

#[tokio::main]
async fn main() -> Result<()> {
    let address = std::env::var("ADDRESS").unwrap_or("127.0.0.1:54321".to_string());
    tracing_subscriber::fmt().with_env_filter("debug").init();
    TlsLoader::init_provider();

    let ks = Arc::new(init::init_keystore(&service_config().KEYS_FOLDER).await?);

    let (service, service_tx) = Service::new(1024);
    let service_handle = service.spawn();

    let anchor_tx = service_tx.clone();
    let state = InnerState::new(service_tx, ks);

    let server_handle = tokio::spawn(async move {
        let server = QuicServer::new(
            address.parse().unwrap(),
            Path::new(".certs/cert.pem"),
            Path::new(".certs/key.pem"),
        )
        .unwrap();
        info!("SFU listening on {}", server.local_addr().unwrap());
        if let Err(e) = server.run(handle_connection, state).await {
            error!("server error: {e}");
        }
    });

    tokio::task::spawn_blocking(|| {
        let mut s = String::new();
        std::io::stdin().read_line(&mut s)
    })
    .await
    .ok();

    info!("shutting down...");
    server_handle.abort();
    anchor_tx.send(ServiceCommand::Shutdown).await.ok();
    service_handle.wait().await.ok();
    Ok(())
}
