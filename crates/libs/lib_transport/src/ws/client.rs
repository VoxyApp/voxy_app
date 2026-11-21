//! WS-клиент поверх wtx: TLS-connector + WS-handshake.

use crate::ws::WsTransport;
use crate::{Error, Result, ws};
use lib_crypto::random::TryRandom;
use lib_crypto::secret::Secret32;
use std::path::Path;
use tracing::info;
use url::Url;
use wtx::net::Uri;
use wtx::rng::{ChaCha20, CryptoSeedableRng};
use wtx::tls::{TlsConfig, TlsConnectorBuilder};
use wtx::web_socket::WebSocketConnector;

pub struct WsClient {
    trust_anchors_pem: Vec<Vec<u8>>,
}

impl WsClient {
    /// Сертификат сервера используется как trust anchor.
    pub fn new(cert_path: &Path) -> Result<Self> {
        let pem = std::fs::read(cert_path)
            .map_err(|e| Error::ConnectionLost(format!("read cert: {e}")))?;
        Ok(Self {
            trust_anchors_pem: vec![pem],
        })
    }

    pub async fn connect(&self, url: Url) -> Result<WsTransport> {
        match url.scheme() {
            "wss" | "https" => {}
            other => {
                return Err(Error::ConnectionLost(format!(
                    "ws backend supports only wss/https, got '{other}'"
                )));
            }
        }

        info!("Connecting to {}", url.as_str());
        let uri = Uri::new(url.to_string());

        // Item = &[u8], а не Vec<u8> — мапим каждый PEM в срез.
        let tls_config =
            TlsConfig::from_trust_anchors_pem(self.trust_anchors_pem.iter().map(|p| p.as_slice()))
                .map_err(|e| Error::ConnectionLost(format!("tls config: {e}")))?;

        let seed = Secret32::try_rand()?;
        let rng = ChaCha20::from_seed(*seed.as_ref())
            .map_err(|e| Error::ConnectionLost(format!("rng: {e}")))?;

        let tls_connector = TlsConnectorBuilder::tokio(uri)
            .build(tls_config, rng)
            .await
            .map_err(|e| Error::ConnectionLost(format!("tls: {e}")))?;
        let ws = WebSocketConnector::default()
            .connect(tls_connector)
            .await
            .map_err(|e| Error::ConnectionLost(format!("ws handshake: {e}")))?;
        info!("✅ Connected to WS server");

        let (transport, engine) = ws::create_ws(ws);
        tokio::spawn(engine);
        Ok(transport)
    }
}
