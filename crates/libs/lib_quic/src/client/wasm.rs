use crate::{Error, Result};
use std::{path::Path, time::Duration};
use tracing::info;
use url::Url;
use webtrans::{Client, ClientBuilder, CongestionControl, Session};

pub struct QuicClient;

impl QuicClient {
    pub fn new() -> Result<Self> {
        // 2. Строим клиент
        let client = ClientBuilder::new()
            .with_transport_config(transport)
            .with_congestion_control(CongestionControl::LowLatency)
            .with_dns_timeout(Duration::from_secs(5))
            .with_handshake_timeout(Duration::from_secs(10))
            .with_server_certificates(cert_chain)?;

        Ok(Self)
    }

    pub async fn connect(&self, url: Url) -> Result<Session> {
        info!("✅ Connecting to {}", url.as_str());

        // connect принимает Url, внутри сам делает DNS lookup
        let session = self.client.connect(url).await?;

        Ok(session)
    }
}
