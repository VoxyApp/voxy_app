use crate::Result;
use crate::quic::transport::QuicTransport;
use crate::tls::TlsLoader;
use lib_utils::time::Duration;
use std::net::SocketAddr;
use std::path::Path;
use tokio::task;
use tracing::{debug, error, info};
use webtrans::quinn::quinn::{TransportConfig, VarInt};
use webtrans::quinn::{Server, ServerBuilder};

pub struct QuicServer {
    server: Server,
    #[allow(unused)]
    addr: SocketAddr,
}

impl QuicServer {
    pub fn new(addr: SocketAddr, cert_path: &Path, key_path: &Path) -> Result<Self> {
        let cert_chain = TlsLoader::load_certificate(cert_path)?;
        let key = TlsLoader::load_private_key(key_path)?;

        // 1. Настраиваем TransportConfig
        let mut transport = TransportConfig::default();
        transport.max_concurrent_bidi_streams(1000_u32.into());
        transport.max_concurrent_uni_streams(1000_u32.into());
        transport.keep_alive_interval(Some(Duration::from_secs(5)));
        transport.stream_receive_window(VarInt::from_u32(1024 * 1024));
        transport.receive_window(VarInt::from_u32(10 * 1024 * 1024));

        // 2. Строим сервер
        let server = ServerBuilder::new()
            .with_addr(addr)
            .with_transport_config(transport)
            .with_handshake_timeout(Duration::from_secs(10))
            .with_certificate(cert_chain, key)?;

        info!("🚀 WebTransport server started on {}", addr);

        Ok(Self { server, addr })
    }

    pub async fn run<H, F, S>(mut self, handler: H, state: S) -> Result<()>
    where
        H: Fn(QuicTransport, S) -> F + Send + Sync + 'static + Clone,
        F: std::future::Future<Output = Result<()>> + Send,
        S: Clone + Send + Sync + 'static,
    {
        // accept() возвращает Option<Result<Request, ServerError>>
        while let Some(request_result) = self.server.accept().await {
            let handler = handler.clone();
            let state = state.clone();

            task::spawn(async move {
                let request = match request_result {
                    Ok(req) => req,
                    Err(e) => {
                        error!("Handshake failed: {}", e);
                        return;
                    }
                };

                debug!("📥 Request for URL: {}", request.url());

                // Request::ok() принимает сессию и отправляет 200 OK
                match request.ok().await {
                    Ok(session) => {
                        debug!("✅ Session established");
                        let transport = QuicTransport::new(session);
                        if let Err(e) = handler(transport, state).await {
                            error!("Session error: {}", e);
                        }
                    }
                    Err(e) => error!("Failed to accept session: {}", e),
                }
            });
        }

        Ok(())
    }

    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.server.local_addr()?)
    }
}
