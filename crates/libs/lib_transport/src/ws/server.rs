//! WS-сервер поверх wtx: TCP-accept → TLS-accept → WS-handshake на соединение.

use crate::traits::StreamTransport;
use crate::ws::transport::WsTransport;
use crate::{Error, Result, ws};
use lib_crypto::random::TryRandom;
use lib_crypto::secret::Secret32;
use std::net::SocketAddr;
use std::path::Path;
use tokio::net::TcpListener;
use tokio::task;
use tracing::{debug, error, info};
use wtx::rng::{ChaCha20, CryptoSeedableRng};
use wtx::tls::{TlsAcceptor, TlsConfig};
use wtx::web_socket::WebSocketAcceptor;

pub struct WsServer {
    addr: SocketAddr,
    cert_pem: Vec<u8>,
    key_pem: Vec<u8>,
    base_rng: ChaCha20,
}

impl WsServer {
    pub fn new(addr: SocketAddr, cert_path: &Path, key_path: &Path) -> Result<Self> {
        // wtx принимает содержимое PEM, а не DER-структуры TlsLoader'а
        // (тот заточен под quinn). Читаем файлы напрямую.
        let cert_pem = std::fs::read(cert_path)
            .map_err(|e| Error::ConnectionLost(format!("read cert: {e}")))?;
        let key_pem =
            std::fs::read(key_path).map_err(|e| Error::ConnectionLost(format!("read key: {e}")))?;

        let seed = Secret32::try_rand()?;
        let base_rng = ChaCha20::from_seed(*seed.as_ref())
            .map_err(|e| Error::ConnectionLost(format!("rng: {e}")))?;

        Ok(Self {
            addr,
            cert_pem,
            key_pem,
            base_rng,
        })
    }

    pub async fn run<H, F, S>(mut self, handler: H, state: S) -> Result<()>
    where
        H: Fn(WsTransport, S) -> F + Send + Sync + 'static + Clone,
        F: std::future::Future<Output = Result<()>> + Send,
        S: Clone + Send + Sync + 'static,
    {
        let listener = TcpListener::bind(self.addr)
            .await
            .map_err(|e| Error::ConnectionLost(format!("bind {}: {e}", self.addr)))?;
        let real_addr = listener
            .local_addr()
            .map_err(|e| Error::ConnectionLost(e.to_string()))?;
        info!("🚀 WS server started on {real_addr}");

        loop {
            let (stream, _peer) = match listener.accept().await {
                Ok(x) => x,
                Err(e) => {
                    error!("accept failed: {e}");
                    continue;
                }
            };

            let handler = handler.clone();
            let state = state.clone();
            let cert_pem = self.cert_pem.clone();
            let key_pem = self.key_pem.clone();
            let mut conn_rng = ChaCha20::from_crypto_rng(&mut self.base_rng)
                .map_err(|e| Error::ConnectionLost(format!("rng: {e}")))?;

            task::spawn(async move {
                let fut = async {
                    // public_key = PEM сертификата, secret_key = PEM приватного ключа.
                    let tls_config = TlsConfig::from_keys_pem(
                        cert_pem.as_slice(),
                        &mut conn_rng,
                        key_pem.as_slice(),
                    )
                    .map_err(|e| Error::ConnectionLost(format!("tls config: {e}")))?;
                    let tls_acceptor = TlsAcceptor::new(tls_config, conn_rng, stream);
                    let ws = WebSocketAcceptor::default()
                        .accept(tls_acceptor)
                        .await
                        .map_err(|e| Error::ConnectionLost(format!("ws handshake: {e}")))?;
                    debug!("✅ WS session established");

                    let (transport, engine) = ws::create_ws(ws);
                    let control = transport.clone();
                    let (_, handler_rslt) = tokio::join!(engine, handler(transport, state));

                    let _ = control.close(0, "").await;
                    handler_rslt
                };
                if let Err(e) = fut.await {
                    error!("Session error: {e}");
                }
            });
        }
    }

    /// Адрес, переданный в `new`. Если порт был 0, реальный порт отличается —
    /// смотри лог строки старта.
    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.addr)
    }
}
