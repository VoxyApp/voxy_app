use crossfire::TrySendError;
use lib_protocol::identifiers::ConnectionId;

use crate::client::OrchestratorClient;
use crate::command::{DisconnectReason, OrchestratorCommand};
use crate::role::ServiceRole;

pub struct ConnGuard<S: ServiceRole> {
    conn_id: ConnectionId,
    orchestrator: OrchestratorClient<S>,
}

impl<S: ServiceRole> ConnGuard<S> {
    pub fn new(conn_id: ConnectionId, orchestrator: OrchestratorClient<S>) -> Self {
        Self {
            conn_id,
            orchestrator,
        }
    }
}

impl<S: ServiceRole> Drop for ConnGuard<S> {
    fn drop(&mut self) {
        let msg = OrchestratorCommand::PeerDisconnected {
            conn: self.conn_id,
            reason: DisconnectReason::ClientClosed,
        };
        match self.orchestrator.raw().try_send(msg) {
            Ok(()) => {}
            Err(TrySendError::Full(msg)) => {
                let tx = self.orchestrator.raw();
                if tokio::runtime::Handle::try_current().is_ok() {
                    tokio::spawn(async move {
                        let _ = tx.send(msg).await;
                    });
                }
            }
            Err(TrySendError::Disconnected(_)) => {}
        }
    }
}
