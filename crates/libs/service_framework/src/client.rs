use std::net::SocketAddr;
use std::time::Duration;

use lib_protocol::PermMask;
use lib_protocol::ResumeHash;
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::StateReader;
use lib_quic::stream::Kind;
use tokio::sync::oneshot;

use crate::channel::{ConnCmdTx, OrchCmdTx};
use crate::command::{DisconnectReason, OrchestratorCommand, RegisterOutcome};
use crate::error::{Error, Result};
use crate::event::InboundMessage;
use crate::role::{AuthContext, ServiceRole, StreamBudget};

pub struct OrchestratorClient<S: ServiceRole> {
    tx: OrchCmdTx<S>,
}

impl<S: ServiceRole> Clone for OrchestratorClient<S> {
    fn clone(&self) -> Self {
        Self {
            tx: self.tx.clone(),
        }
    }
}

impl<S: ServiceRole> OrchestratorClient<S> {
    pub fn new(tx: OrchCmdTx<S>) -> Self {
        Self { tx }
    }

    pub fn raw(&self) -> OrchCmdTx<S> {
        self.tx.clone()
    }

    pub async fn register(
        &self,
        conn_id: ConnectionId,
        state: StateReader<S::State>,
        budget: StreamBudget,
        resume_hash: Option<ResumeHash>,
        conn_tx: ConnCmdTx<S>,
        control_stream_id: StreamId,
    ) -> Result<RegisterOutcome> {
        let (resp_tx, resp_rx) = oneshot::channel();
        self.tx
            .send(OrchestratorCommand::Register {
                conn_id,
                state,
                budget,
                resume_hash,
                conn_tx,
                control_stream_id,
                resp: resp_tx,
            })
            .await
            .map_err(|_| Error::ChannelClosed)?;
        match tokio::time::timeout(Duration::from_secs(5), resp_rx).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => Err(Error::RegisterTimeout),
            Err(_) => Err(Error::RegisterTimeout),
        }
    }

    pub fn peer_connected(&self, conn: ConnectionId, auth: AuthContext, addr: SocketAddr) {
        let _ = self
            .tx
            .try_send(OrchestratorCommand::PeerConnected { conn, auth, addr });
    }

    pub fn peer_disconnected(&self, conn: ConnectionId, reason: DisconnectReason) {
        let _ = self
            .tx
            .try_send(OrchestratorCommand::PeerDisconnected { conn, reason });
    }

    pub fn stream_opened(&self, conn: ConnectionId, stream_id: StreamId, kind: Kind) {
        let _ = self.tx.try_send(OrchestratorCommand::StreamOpened {
            conn,
            stream_id,
            kind,
        });
    }

    pub fn stream_closed(&self, conn: ConnectionId, stream_id: StreamId) {
        let _ = self
            .tx
            .try_send(OrchestratorCommand::StreamClosed { conn, stream_id });
    }

    pub async fn inbound(
        &self,
        conn: ConnectionId,
        stream_id: StreamId,
        msg: InboundMessage<S>,
    ) -> Result<()> {
        self.tx
            .send(OrchestratorCommand::Inbound {
                conn,
                stream_id,
                msg,
            })
            .await
            .map_err(|_| Error::ChannelClosed)
    }
}
