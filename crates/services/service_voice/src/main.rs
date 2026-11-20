use std::path::Path;
use std::sync::Arc;

use lib_transport::tls::TlsLoader;
use service_framework::Runtime;
use service_voice::{Result, VoiceService, init, orchestrator::VoiceOrchestrator, service_config};
use tracing::info;

#[tokio::main]
async fn main() -> Result<()> {
    let address = std::env::var("ADDRESS").unwrap_or("127.0.0.1:54321".to_string());
    tracing_subscriber::fmt().with_env_filter("debug").init();
    TlsLoader::init_provider();

    let ks = Arc::new(init::init_keystore(&service_config().KEYS_FOLDER).await?);

    let (running, local) = Runtime::<VoiceService, VoiceOrchestrator>::serve(
        address.parse().unwrap(),
        Path::new(".certs/cert.pem"),
        Path::new(".certs/key.pem"),
        ks,
        1024,
    )
    .await?;

    info!("SFU listening on {local}");

    tokio::task::spawn_blocking(|| {
        let mut s = String::new();
        std::io::stdin().read_line(&mut s)
    })
    .await
    .ok();

    info!("shutting down...");
    running.shutdown().await?;
    Ok(())
}
