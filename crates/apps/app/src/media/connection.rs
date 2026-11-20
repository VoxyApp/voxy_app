//! Установка QUIC-сессии. Одна на всё приложение — переиспользуется
//! и audio-, и video-pipeline'ом.

use crate::{Error, Result};
use lib_transport::quic::{QuicClient, transport::QuicTransport};
use tracing::{error, info};

/// Открывает соединение с SFU. Возвращает клиента и сессию.
/// Клиента держим вместе с сессией — `Session` может из него что-то
/// запрашивать, и без клиента сессия инвалидна.
pub async fn connect(url: String) -> Result<(QuicClient, QuicTransport)> {
    const CERT_DER: &[u8] = include_bytes!("../../../../../.certs/cert.der");
    let client = QuicClient::with_cert_der(CERT_DER)?;

    let session = client.connect(url.parse().unwrap()).await.map_err(|e| {
        error!("connection failed: {e}");
        Error::from(e)
    })?;

    info!("✅ Client connected");
    Ok((client, session))
}
