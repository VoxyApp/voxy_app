use lib_auth::token::keystore::KeyStore;
use lib_transport::quic::QuicServer;
use std::marker::PhantomData;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use crate::channel::{OrchCmdTx, orchestrator_channel};
use crate::client::OrchestratorClient;
use crate::command::OrchestratorCommand;
use crate::error::{Error, Result};
use crate::handshake::{InnerState, handle_connection};
use crate::orchestrator::OrchestratorLogic;
use crate::role::ServiceRole;
use crate::service::{Service, ServiceHandle};

pub struct Runtime<S: ServiceRole, L: OrchestratorLogic<S>> {
    _marker: PhantomData<(S, L)>,
}

impl<S: ServiceRole, L: OrchestratorLogic<S>> Runtime<S, L> {
    /// Spawn the orchestrator task and return everything needed to run a
    /// `QuicServer` by hand.
    pub fn spawn(
        ks: Arc<KeyStore>,
        channel_size: usize,
    ) -> (ServiceHandle, InnerState<S>, OrchCmdTx<S>) {
        let (tx, rx) = orchestrator_channel::<S>(channel_size);
        let anchor_tx = tx.clone();
        let service = Service::<S, L>::new(rx);
        let handle = service.spawn();
        let client = OrchestratorClient::new(tx);
        let inner = InnerState::new(client, ks);
        (handle, inner, anchor_tx)
    }

    /// Spawn the orchestrator and the `QuicServer` in one call.
    ///
    /// Returns a [`RunningService`] that owns both handles and the shutdown
    /// anchor. Most services should use this instead of `spawn` + manual
    /// `QuicServer::run`.
    pub async fn serve(
        addr: SocketAddr,
        cert: &Path,
        key: &Path,
        ks: Arc<KeyStore>,
        channel_size: usize,
    ) -> Result<(RunningService<S>, SocketAddr)> {
        let server = QuicServer::new(addr, cert, key)
            .map_err(|e| Error::Internal(format!("quic server: {e:?}")))?;

        let local = server
            .local_addr()
            .map_err(|e| Error::Internal(format!("quic local_addr: {e:?}")))?;

        let (service, inner, anchor_tx) = Self::spawn(ks, channel_size);
        let server_handle =
            tokio::spawn(async move { server.run(handle_connection::<S>, inner).await });

        Ok((
            RunningService {
                service,
                server: server_handle,
                anchor_tx,
            },
            local,
        ))
    }
}

/// Both halves of a running service: the orchestrator task and the
/// `QuicServer` task. Call [`shutdown`](Self::shutdown) for graceful stop.
pub struct RunningService<S: ServiceRole> {
    pub service: ServiceHandle,
    pub server: tokio::task::JoinHandle<lib_transport::Result<()>>,
    anchor_tx: OrchCmdTx<S>,
}

impl<S: ServiceRole> RunningService<S> {
    pub async fn shutdown(self) -> Result<()> {
        self.server.abort();
        let _ = self.anchor_tx.send(OrchestratorCommand::Shutdown).await;
        self.service.wait().await
    }
}
