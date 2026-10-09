use super::Result;
use crate::tls::TlsLoader;
use std::path::Path;
use std::time::Duration;
use tracing::info;
use url::Url;
use webtrans::quinn::quinn::TransportConfig;
use webtrans::quinn::{Client, ClientBuilder, CongestionControl, Session};

pub struct QuicClient {
    client: Client,
}

impl QuicClient {
    pub fn new(cert_path: &Path) -> Result<Self> {
        let cert_chain = TlsLoader::load_certificate(cert_path)?;

        // 1. Настраиваем TransportConfig
        let mut transport = TransportConfig::default();
        transport.keep_alive_interval(Some(Duration::from_secs(5)));
        transport.max_concurrent_bidi_streams(1000_u32.into());
        transport.max_concurrent_uni_streams(1000_u32.into());

        // 2. Строим клиент
        let client = ClientBuilder::new()
            .with_transport_config(transport)
            .with_congestion_control(CongestionControl::LowLatency)
            .with_dns_timeout(Duration::from_secs(5))
            .with_handshake_timeout(Duration::from_secs(10))
            .with_server_certificates(cert_chain)?;

        Ok(Self { client })
    }

    pub async fn connect(&self, url: Url) -> Result<Session> {
        info!("✅ Connecting to {}", url.as_str());

        // connect принимает Url, внутри сам делает DNS lookup
        let session = self.client.connect(url).await?;

        Ok(session)
    }
}
