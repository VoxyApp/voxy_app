//! Установка QUIC-сессии. Одна на всё приложение — переиспользуется
//! и audio-, и video-pipeline'ом.

use crate::{Error, Result};
use lib_transport::quic::{QuicClient, transport::QuicTransport};
use tracing::{error, info};

/// Открывает соединение с SFU. Возвращает клиента и сессию.
/// Клиента держим вместе с сессией — `Session` может из него что-то
/// запрашивать, и без клиента сессия инвалидна.
pub async fn connect(url: String) -> Result<(QuicClient, QuicTransport)> {
    // Validate before creating a client, so malformed input never opens resources.
    let url = url.parse().map_err(|error| {
        Error::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("invalid media URL: {error}"),
        ))
    })?;
    const CERT_DER: &[u8] = include_bytes!("../../../../../.certs/cert.der");
    let client = QuicClient::with_cert_der(CERT_DER)?;

    let session = client.connect(url).await.map_err(|e| {
        error!("connection failed: {e}");
        Error::from(e)
    })?;

    info!("✅ Client connected");
    Ok((client, session))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_utils::test::tokio_target_test;

    #[tokio_target_test]
    async fn malformed_url_returns_invalid_input_without_connecting() {
        assert!(matches!(
            connect("not a URL".into()).await,
            Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::InvalidInput
        ));
    }
}
