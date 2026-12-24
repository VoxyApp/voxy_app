use lib_transport::quic::QuicServer;
use tokio::time;
#[cfg(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
))]
use tokio_with_wasm as tokio;

use lib_protocol::{Identity, Slot, Ssrc};
use lib_transport::quic::transport::QuicTransport;
use lib_transport::{
    Result,
    datagram::{Datagram, DatagramFlags, DatagramType},
    quic::QuicClient,
    tls::TlsLoader,
};
use lib_utils::time::Duration;
use std::path::Path;
#[cfg(not(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
)))]
use tokio;
use tracing::{error, info, warn};

const SSRC_CLIENT: Ssrc = Ssrc(1001);
const SSRC_SERVER: Ssrc = Ssrc(2001);

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter("info,lib_transport=debug")
        .init();

    TlsLoader::init_provider();
    // Запускаем сервер в фоне
    let server_handle = tokio::spawn(async move {
        if let Err(e) = server().await {
            error!("Error in server: {e}");
        }
    });

    // Даем серверу время запуститься
    time::sleep(Duration::from_millis(300)).await;

    // Запускаем клиента
    let client_handle = tokio::spawn(async move {
        if let Err(e) = client().await {
            error!("Error in client: {e}");
        }
    });

    // Ждем 30 секунд
    time::sleep(Duration::from_secs(30)).await;

    info!("Shutting down...");
    server_handle.abort();
    client_handle.abort();

    Ok(())
}

async fn server() -> Result<()> {
    info!("🔊 Server starting on 127.0.0.1:54321");

    let server = QuicServer::new(
        "127.0.0.1:54321".parse().unwrap(),
        Path::new(".certs/cert.pem"),
        Path::new(".certs/key.pem"),
    )?;

    let server_addr = server.local_addr()?;
    info!("✅ Server listening on {}", server_addr);

    server
        .run(
            |transport, _state| async move {
                info!(
                    "📡 Client connected from {:?}",
                    transport.session().remote_address()
                );

                let slot = Slot(1);
                let mut datagram = Datagram::new(transport);

                let mut packet_count = 0u64;

                loop {
                    tokio::select! {
                        Some(dgram) = datagram.receive() => {
                            match dgram.typ {
                                DatagramType::Voice => {
                                    packet_count += 1;
                                    info!(
                                        "🎵 [SERVER] Received voice #{}: identity={}, size={} bytes",
                                        packet_count, dgram.identity, dgram.data.len()
                                    );

                                    // Эхо обратно клиенту (меняем SSRC на серверный)
                                    if let Err(e) = datagram.forward(dgram, Identity(SSRC_SERVER, slot)).await {
                                        error!("Failed to echo: {}", e);
                                    }
                                },
                                DatagramType::Heartbeat => {
                                    info!("💓 [SERVER] Heartbeat from client");
                                },
                                _ => {

                                },
                            }
                        }
                        else => break,
                    }
                }

                info!("👋 Client disconnected");
                Ok(())
            },
            (),
        )
        .await?;

    Ok(())
}

async fn client() -> Result<()> {
    info!("🎤 Client starting");

    let client = QuicClient::new(Path::new(".certs/cert.pem"))?;
    let transport = client
        .connect("https://127.0.0.1:54321".parse().unwrap())
        .await?;

    info!("✅ Connected to server");

    let slot = Slot(1);
    let mut datagram = Datagram::new(transport)
        .with_opus(Identity(SSRC_CLIENT, slot))
        .with_codec(Identity(SSRC_CLIENT, Slot(0)), 10, 10);

    // Генерируем тестовый звук (синусоида 440Hz)
    let test_audio = generate_test_audio();

    info!("📤 Sending 10 test packets...");

    for i in 0..10 {
        // Отправляем тестовый пакет
        if let Err(e) = datagram
            .send_opus(&test_audio, Identity(SSRC_CLIENT, slot))
            .await
        {
            error!("Failed to send: {}", e);
        } else {
            info!("📤 Sent packet #{}", i + 1);
        }

        // Отправляем heartbeat каждые 2 секунды
        if i % 2 == 0 {
            let heartbeat_data = format!("ping-{}", i);
            if let Err(e) = datagram
                .send(
                    heartbeat_data.as_bytes(),
                    DatagramFlags::empty(),
                    lib_transport::datagram::DatagramType::Heartbeat,
                    Identity(SSRC_CLIENT, Slot(0)),
                )
                .await
            {
                warn!("Heartbeat send failed: {}", e);
            }
        }

        // Пытаемся получить ответ от сервера
        tokio::select! {
            Some(dgram) = datagram.receive() => {
                info!(
                    "📥 [CLIENT] Echo received: identity={}, size={} bytes",
                    dgram.identity, dgram.data.len()
                );
            }
            _ = time::sleep(Duration::from_millis(20)) => {
                // Нет ответа, продолжаем
            }
        }

        time::sleep(Duration::from_millis(500)).await;
    }

    info!("✅ Client finished");
    Ok(())
}

fn generate_test_audio() -> Vec<u8> {
    // Опус фрейм обычно 20ms = 960 samples при 48kHz
    // Но для теста сделаем маленький паттерн
    let pattern: Vec<u8> = (0..32).map(|i| (i * 8) as u8).collect();
    pattern
}
