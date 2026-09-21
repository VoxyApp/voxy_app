use crate::tls::TlsLoader;

use super::Result;
use quinn::{ClientConfig, Connection, Endpoint};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use tracing::info;

pub struct QuicClient {
    endpoint: Endpoint,
    config: ClientConfig,
}

impl QuicClient {
    pub async fn new(cert_path: &Path) -> Result<Self> {
        let cert_chain = TlsLoader::load_certificate(cert_path)?;
        let crypto = TlsLoader::build_client_config(cert_chain)?;

        let mut transport = quinn::TransportConfig::default();
        transport.keep_alive_interval(Some(std::time::Duration::from_secs(5)));

        let mut client_config = ClientConfig::new(crypto);
        client_config.transport_config(Arc::new(transport));

        let endpoint = Endpoint::client("0.0.0.0:0".parse()?)?;

        Ok(Self {
            endpoint,
            config: client_config,
        })
    }

    pub async fn connect(&self, addr: SocketAddr, server_name: &str) -> Result<Connection> {
        let connection = self
            .endpoint
            .connect_with(self.config.clone(), addr, server_name)?
            .await?;

        info!("✅ Connected to server at {}", addr);
        Ok(connection)
    }
}
