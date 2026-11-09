use lib_quic::bus::VoiceBus;
use lib_quic::{server::QuicServer, tls::TlsLoader};
use lib_services::voice_control::EventBus;

use service_voice::Result;
use service_voice::sfu::{RoomConfig, RoomHandle, SfuState, handle_connection};

use std::{env, path::Path};
use tracing::{error, info};

#[tokio::main]
async fn main() -> Result<()> {
    let address = env::var("ADDRESS").unwrap_or("127.0.0.1:54321".to_string());
    tracing_subscriber::fmt().with_env_filter("debug").init();
    TlsLoader::init_provider();

    // 1. Две шины (каждая на своём потоке)
    let voice_bus = VoiceBus::spawn();
    let event_bus = EventBus::spawn();

    // 2. Комната
    let room = RoomHandle::spawn(
        voice_bus.sender(),
        event_bus.sender(),
        RoomConfig::default(),
    )?;
    let state = SfuState {
        room: room.sender(),
    };

    // 3. QUIC server
    let server_handle = tokio::spawn(async move {
        let server = QuicServer::new(
            address.parse().unwrap(),
            Path::new(".certs/cert.pem"),
            Path::new(".certs/key.pem"),
        )
        .unwrap();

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

    // 5. Graceful shutdown
    info!("Shutting down...");
    server_handle.abort();

    // Drop RoomHandle → Drop impl шлёт Shutdown + abort'ит coordinator,
    // который чистит VoiceBus и EventBus (см. RoomCoordinator::Shutdown).
    drop(room);

    // Явно дропаем шины — их потоки завершатся корректно,
    // а не при выходе из main.
    drop(voice_bus);
    drop(event_bus);

    Ok(())
}
