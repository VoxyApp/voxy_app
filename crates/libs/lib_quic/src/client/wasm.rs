use crate::{Error, Result};
use webtrans::{ClientBuilder, CongestionControl};

impl super::QuicClient {
    pub fn new() -> Result<Self> {
        let client = ClientBuilder::new()
            .with_congestion_control(CongestionControl::LowLatency)
            .with_system_roots();

        Ok(Self { client })
    }

    /// Создаёт клиент с pinned хешами сертификатов (SHA-256 fingerprints).
    pub fn with_certificate_hashes(cert_hashes: Vec<Vec<u8>>) -> Result<Self> {
        let client = ClientBuilder::new()
            .with_congestion_control(CongestionControl::LowLatency)
            .with_server_certificate_hashes(cert_hashes);

        Ok(Self { client })
    }
}
