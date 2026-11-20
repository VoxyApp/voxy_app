use crossfire::TrySendError;
use lib_protocol::identifiers::ConnectionId;

use crate::client::OrchestratorClient;
use crate::command::{DisconnectReason, OrchestratorCommand};
use crate::role::ServiceRole;

/// RAII guard for a live connection.
///
/// Sends `PeerDisconnected` exactly once when dropped. `Connection` lives
/// only inside `run_handshake` in a `tokio::spawn`, so `new` requires a
/// current runtime — captured once, used in `drop` even if the runtime
/// context is no longer available there.
pub struct ConnGuard<S: ServiceRole> {
    conn_id: ConnectionId,
    orchestrator: OrchestratorClient<S>,
    runtime: tokio::runtime::Handle,
}

impl<S: ServiceRole> ConnGuard<S> {
    pub fn new(conn_id: ConnectionId, orchestrator: OrchestratorClient<S>) -> Self {
        Self {
            conn_id,
            orchestrator,
            // Panics outside a tokio runtime — correct, since ConnGuard is
            // only created inside run_handshake within tokio::spawn.
            runtime: tokio::runtime::Handle::current(),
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
                let conn = self.conn_id;
                self.runtime.spawn(async move {
                    if tx.send(msg).await.is_err() {
                        tracing::error!(
                            conn = %conn,
                            "lost PeerDisconnected: orchestrator closed",
                        );
                    }
                });
            }
            Err(TrySendError::Disconnected(_)) => {
                // Orchestrator already gone — end of service, not our case.
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use lib_protocol::identifiers::IdUuid;

    use super::*;
    use crate::channel::orchestrator_channel;
    use crate::command::OrchestratorCommand;
    use crate::testing::{MockRole, conn_id};

    type S = MockRole;

    #[tokio::test]
    async fn drop_sends_peer_disconnected_when_capacity_available() {
        let (tx, mut rx) = orchestrator_channel::<S>(4);
        let cid = conn_id();
        let client = OrchestratorClient::new(tx);
        let guard = ConnGuard::<S>::new(cid, client);
        drop(guard);

        match rx.recv().await.unwrap() {
            OrchestratorCommand::PeerDisconnected { conn, .. } => {
                assert_eq!(conn, cid);
            }
            _ => panic!("expected PeerDisconnected"),
        }
    }

    #[tokio::test]
    async fn drop_spawns_send_when_full() {
        let (tx, mut rx) = orchestrator_channel::<S>(1);
        let cid = conn_id();

        // Fill the channel to capacity so try_send returns Full.
        let filler = OrchestratorClient::new(tx.clone());
        filler.peer_connected(
            conn_id(),
            crate::AuthContext {
                user_id: lib_protocol::identifiers::UserId::new_v4(),
                perm_mask: lib_protocol::PermMask::default(),
            },
            "127.0.0.1:0".parse().unwrap(),
        );

        let client = OrchestratorClient::new(tx);
        let guard = ConnGuard::<S>::new(cid, client);
        drop(guard);

        // Drain the filler, then wait for the spawned PeerDisconnected.
        let mut saw = false;
        for _ in 0..2 {
            match rx.recv().await {
                Ok(OrchestratorCommand::PeerDisconnected { conn, .. }) => {
                    if conn == cid {
                        saw = true;
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        assert!(saw, "expected PeerDisconnected for the dropped guard");
    }
}
