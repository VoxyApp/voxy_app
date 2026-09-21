use super::Result;
use crate::tls::TlsLoader;
use quinn::{Endpoint, Incoming, ServerConfig, VarInt};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::task;
use tracing::{debug, error, info};

pub struct QuicServer {
    endpoint: Endpoint,
    #[allow(unused)]
    config: Arc<ServerConfig>,
    #[allow(unused)]
    addr: SocketAddr,
}

impl QuicServer {
    pub async fn new(
        addr: SocketAddr,
        cert_path: &std::path::Path,
        key_path: &std::path::Path,
    ) -> Result<Self> {
        let cert_chain = TlsLoader::load_certificate(cert_path)?;
        let key = TlsLoader::load_private_key(key_path)?;
        let crypto = TlsLoader::build_server_config(cert_chain, key)?;

        let mut transport = quinn::TransportConfig::default();
        transport.max_concurrent_bidi_streams(1000_u32.into());
        transport.max_concurrent_uni_streams(1000_u32.into());
        transport.keep_alive_interval(Some(std::time::Duration::from_secs(5)));

        // Увеличиваем окна для лучшей производительности
        transport.stream_receive_window(VarInt::from_u32(1024 * 1024_u32)); // 1MB
        transport.receive_window(VarInt::from_u32(10 * 1024 * 1024_u32)); // 10MB

        let mut server_config = ServerConfig::with_crypto(crypto);
        server_config.transport = Arc::new(transport);

        let endpoint = Endpoint::server(server_config.clone(), addr)?;

        info!("🚀 QUIC server started on {}", addr);

        Ok(Self {
            endpoint,
            config: Arc::new(server_config),
            addr,
        })
    }

    pub async fn run<H, F, S>(self, handler: H, state: S) -> Result<()>
    where
        H: Fn(quinn::Connection, S) -> F + Send + Sync + 'static + Clone,
        F: std::future::Future<Output = Result<()>> + Send,
        S: Clone + Send + Sync + 'static,
    {
        while let Some(incoming) = self.endpoint.accept().await {
            let handler = handler.clone();
            let state = state.clone();

            task::spawn(async move {
                if let Err(e) = handle_incoming(incoming, state, handler).await {
                    error!("Connection error: {}", e);
                }
            });
        }

        Ok(())
    }

    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.endpoint.local_addr()?)
    }
}

async fn handle_incoming<H, F, S>(incoming: Incoming, state: S, handler: H) -> Result<()>
where
    H: Fn(quinn::Connection, S) -> F + Send + Sync,
    F: std::future::Future<Output = Result<()>> + Send,
    S: Clone,
{
    let connection = incoming.await?;
    debug!("✅ Client connected: {}", connection.remote_address());
    handler(connection, state).await
}
