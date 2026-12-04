use std::net::SocketAddr;

use crossfire::oneshot::oneshot;
use lib_protocol::PermMask;
use lib_protocol::ResumeHash;
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::StateReader;
use lib_transport::stream::Kind;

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
        let (resp_tx, resp_rx) = oneshot();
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
        match tokio::time::timeout(S::REGISTER_TIMEOUT, resp_rx).await {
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

    pub async fn inbound(&self, conn: ConnectionId, msg: InboundMessage<S>) -> Result<()> {
        self.tx
            .send(OrchestratorCommand::Inbound { conn, msg })
            .await
            .map_err(|_| Error::ChannelClosed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::{conn_channel, orchestrator_channel};
    use crate::testing::{MockRole, base_state, conn_id};
    use lib_protocol::state::StateHandle;

    async fn register(client: &OrchestratorClient<MockRole>) -> Result<RegisterOutcome> {
        let (_writer, reader) = StateHandle::new(base_state()).split();
        let (conn_tx, _conn_rx) = conn_channel::<MockRole>();
        client
            .register(
                conn_id(),
                reader,
                StreamBudget::new(),
                None,
                conn_tx,
                StreamId::new(0),
            )
            .await
    }

    #[tokio::test]
    async fn dropped_registration_response_maps_to_register_timeout() {
        let (tx, mut rx) = orchestrator_channel::<MockRole>(1);
        let client = OrchestratorClient::new(tx);
        let responder = async {
            let OrchestratorCommand::Register { resp, .. } = rx.recv().await.unwrap() else {
                panic!("expected registration");
            };
            drop(resp);
        };
        let (result, ()) = tokio::join!(register(&client), responder);
        assert!(matches!(result, Err(Error::RegisterTimeout)));
    }

    #[tokio::test]
    async fn registration_timeout_allows_late_response_from_spawned_task() {
        let (tx, mut rx) = orchestrator_channel::<MockRole>(1);
        let client = OrchestratorClient::new(tx);
        let request = tokio::spawn(async move { register(&client).await });
        let OrchestratorCommand::Register { resp, .. } = rx.recv().await.unwrap() else {
            panic!("expected registration");
        };
        assert!(matches!(
            request.await.unwrap(),
            Err(Error::RegisterTimeout)
        ));
        tokio::spawn(async move {
            resp.send(Ok(RegisterOutcome { resumed: false }));
        })
        .await
        .unwrap();
    }
}
