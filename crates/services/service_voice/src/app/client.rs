use lib_protocol::ResumeHash;
use lib_protocol::StreamType;
use lib_protocol::identifiers::{ConnectionId, UserId};
use lib_protocol::state::StateReader;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::sync::oneshot;

use crate::Error;
use crate::app::channel::{ConnCmdTxAsync, ServiceCmdTxAsync};
use crate::app::command::{RegisterOutcome, ServiceCommand};
use crate::app::event::InboundMessage;
use crate::app::ids::{StreamBudget, StreamKey};
use crate::app::state::ConnectionState;

// ... existing ClientHello / VoiceClient below ...

/// Typed wrapper over the Service command channel.
#[derive(Clone)]
pub struct ServiceClient {
    tx: ServiceCmdTxAsync,
}

impl ServiceClient {
    pub fn new(tx: ServiceCmdTxAsync) -> Self {
        Self { tx }
    }

    /// Clone of the raw sender — needed for `ConnGuard`.
    pub fn raw(&self) -> ServiceCmdTxAsync {
        self.tx.clone()
    }

    pub async fn register(
        &self,
        state: StateReader<ConnectionState>,
        budget: StreamBudget,
        resume_hash: Option<ResumeHash>,
        conn_tx: ConnCmdTxAsync,
    ) -> Result<RegisterOutcome, Error> {
        let (resp_tx, resp_rx) = oneshot::channel();
        self.tx
            .send(ServiceCommand::Register {
                state,
                budget,
                resume_hash,
                conn_tx,
                resp: resp_tx,
            })
            .await
            .map_err(|_| Error::Internal("service channel closed".into()))?;

        match tokio::time::timeout(Duration::from_secs(5), resp_rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(Error::Internal("service dropped register response".into())),
            Err(_) => Err(Error::Internal("service register timeout".into())),
        }
    }

    pub fn stream_opened(&self, conn: ConnectionId, key: StreamKey, ty: StreamType) {
        let _ = self
            .tx
            .try_send(ServiceCommand::StreamOpened { conn, key, ty });
    }

    pub fn stream_closed(&self, conn: ConnectionId, key: StreamKey) {
        let _ = self.tx.try_send(ServiceCommand::StreamClosed { conn, key });
    }

    pub async fn inbound(&self, conn: ConnectionId, msg: InboundMessage) -> Result<(), Error> {
        self.tx
            .send(ServiceCommand::Inbound { conn, msg })
            .await
            .map_err(|_| Error::Internal("service channel closed".into()))
    }
}
