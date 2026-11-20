use crate::Result;
use crate::quic::transport::QuicTransport;
use lib_crypto::hash::Sha256Hash;
use tracing::info;
use url::Url;
use webtrans::{Client, Session};

#[cfg(target_arch = "wasm32")]
mod wasm;
#[cfg(target_arch = "wasm32")]
#[allow(unused)]
pub use wasm::*;

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
#[allow(unused)]
pub use native::*;

pub struct QuicClient {
    pub(crate) client: Client,
}

impl QuicClient {
    /// Создаёт клиент из DER-сертификата (вычисляет SHA-256 хеш).
    pub fn with_cert_der(cert_der: &[u8]) -> Result<Self> {
        let cert_hash = Sha256Hash::from_data(cert_der);
        Self::with_cert_hash(cert_hash.as_bytes().to_vec())
    }

    /// Создаёт клиент с pinned хешем сертификата (SHA-256 fingerprint).
    pub fn with_cert_hash(hash: Vec<u8>) -> Result<Self> {
        Self::with_certificate_hashes(vec![hash])
    }

    pub async fn connect(&self, url: Url) -> Result<QuicTransport> {
        info!("Connecting to {}", url.as_str());
        let session = self.client.connect(url.clone()).await?;
        info!("✅ Connected to QUIC server");

        Ok(QuicTransport::new(session))
    }
}
