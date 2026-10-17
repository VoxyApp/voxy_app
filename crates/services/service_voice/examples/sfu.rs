use lib_common::runtime::tokio;
use lib_protocol::{Identity, Ssrc};
use lib_quic::{
    datagram::{Datagram, DatagramType},
    server::QuicServer,
    tls::TlsLoader,
};
use service_voice::Result;
use std::{env, io, path::Path};
use tracing::{debug, error, info};

const SSRC_SERVER: Ssrc = Ssrc(2001);

#[tokio::main]
async fn main() -> Result<()> {
    let address = env::var("ADDRESS").unwrap_or("127.0.0.1:54321".to_string());

    tracing_subscriber::fmt()
        .with_env_filter("info,lib_quic=debug")
        .init();

    TlsLoader::init_provider();

    let server_handle = tokio::spawn(async move {
        if let Err(e) = server(address).await {
            error!("Error in server: {e}");
        }
    });

    let mut s = String::new();
    io::stdin().read_line(&mut s)?;

    info!("Shutting down...");
    server_handle.abort();

    Ok(())
}

async fn server(address: String) -> Result<()> {
    info!("🔊 Server starting on {}", address);

    let server = QuicServer::new(
        address.parse().unwrap(),
        Path::new(".certs/cert.pem"),
        Path::new(".certs/key.pem"),
    )
    .unwrap();

    let server_addr = server.local_addr().unwrap();
    info!("✅ Server listening on {}", server_addr);

    server
        .run(
            |conn, _state| async move {
                info!("📡 Client connected from {}", conn.remote_address());

                let mut datagram = Datagram::new(conn);

                let mut voice_count = 0u64;
                let mut heartbeat_count = 0u64;

                loop {
                    tokio::select! {
                        Some(dgram) = datagram.receive() => {
                            match dgram.typ {
                                DatagramType::Voice => {
                                    voice_count += 1;
                                    debug!(
                                        "🎵 [SERVER] Voice #{}: identity={}, size={}, seq={}, timestamp={}",
                                        voice_count, dgram.identity, dgram.data.len(), dgram.sequence, dgram.timestamp
                                    );

                                    // Forward с сохранением sequence/timestamp
                                    let identity = Identity(SSRC_SERVER, dgram.slot());
                                    if let Err(e) = datagram.forward(dgram, identity).await {
                                        error!("Failed to forward voice: {}", e);
                                    }
                                },
                                DatagramType::Heartbeat => {
                                    heartbeat_count += 1;
                                    debug!(
                                        "💓 [SERVER] Heartbeat #{}: identity={}, size={}",
                                        heartbeat_count, dgram.identity, dgram.data.len()
                                    );

                                    let identity = Identity(SSRC_SERVER, dgram.slot());
                                    if let Err(e) = datagram.forward(dgram, identity).await {
                                        error!("Failed to forward heartbeat: {}", e);
                                    }
                                }
                                _ => {
                                    debug!(
                                        "📦 [SERVER] Other packet: type={:?}, identity={}, size={}",
                                        dgram.typ, dgram.identity, dgram.data.len()
                                    );
                                },
                            }

                            // Логируем статистику каждые 100 пакетов
                            if voice_count + heartbeat_count > 0 && (voice_count + heartbeat_count) % 100 == 0 {
                                let stats = datagram.stats();
                                info!(
                                    "📊 Stats: voice={}, heartbeat={}, recv={}, sent={}, errors={}",
                                    voice_count,
                                    heartbeat_count,
                                    stats.packets_received.load(std::sync::atomic::Ordering::Relaxed),
                                    stats.packets_sent.load(std::sync::atomic::Ordering::Relaxed),
                                    stats.send_errors.load(std::sync::atomic::Ordering::Relaxed),
                                );

                            }
                        }
                        else => break,
                    }
                }

                info!(
                    "👋 Client disconnected. Stats: voice={}, heartbeat={}",
                    voice_count, heartbeat_count
                );

                Ok(())
            },
            (),
        )
        .await
        .unwrap();

    Ok(())
}
