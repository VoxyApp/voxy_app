use crate::{Error, Result, tls::TlsLoader};
use lib_utils::time::Duration;
use std::path::Path;
use webtrans::{ClientBuilder, CongestionControl, quinn::quinn::TransportConfig};

impl super::QuicClient {
    pub fn new(cert_path: &Path) -> Result<Self> {
        let cert_chain = TlsLoader::load_certificate(cert_path)?;
        let client = Self::build_client()?.with_server_certificates(cert_chain)?;
        Ok(Self { client })
    }

    /// Создаёт клиент с pinned хешами сертификатов (SHA-256 fingerprints).
    pub fn with_certificate_hashes(cert_hashes: Vec<Vec<u8>>) -> Result<Self> {
        let client = Self::build_client()?.with_server_certificate_hashes(cert_hashes)?;
        Ok(Self { client })
    }

    fn build_client() -> Result<ClientBuilder> {
        let mut transport = TransportConfig::default();
        transport.keep_alive_interval(Some(Duration::from_secs(5)));
        transport.max_concurrent_bidi_streams(1000_u32.into());
        transport.max_concurrent_uni_streams(1000_u32.into());

        Ok(ClientBuilder::new()
            .with_transport_config(transport)
            .with_congestion_control(CongestionControl::LowLatency)
            .with_dns_timeout(Duration::from_secs(5))
            .with_handshake_timeout(Duration::from_secs(10)))
    }
}
