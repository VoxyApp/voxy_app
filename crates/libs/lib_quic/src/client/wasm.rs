use crate::{Error, Result};
use tracing::info;
use url::Url;
use webtrans::{Client, ClientBuilder, CongestionControl, Session};

pub struct QuicClient {
    // Client уже настроен в new() и готов к connect()
    client: Client,
}

impl QuicClient {
    /// Создаёт клиент, использующий системные корневые сертификаты браузера.
    pub fn new() -> Result<Self> {
        let client = ClientBuilder::new()
            .with_congestion_control(CongestionControl::LowLatency)
            .with_system_roots();

        Ok(Self { client })
    }

    /// Создаёт клиент с pinned сертификатом (SHA-256 fingerprint).
    /// Полезно, если сервер использует self-signed сертификат.
    pub fn with_cert_hash(hash: Vec<u8>) -> Result<Self> {
        let client = ClientBuilder::new()
            .with_congestion_control(CongestionControl::LowLatency)
            .with_server_certificate_hashes(vec![hash]);

        Ok(Self { client })
    }

    pub async fn connect(&self, url: Url) -> Result<Session> {
        info!("✅ Connecting to {} (wasm)", url.as_str());
        let session = self.client.connect(url).await?;
        Ok(session)
    }
}
