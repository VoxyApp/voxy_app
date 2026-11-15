use crate::app::channel::ServiceCmdTxAsync;
use crate::app::command::ServiceCommand;
use crossfire::TrySendError;
use lib_protocol::identifiers::ConnectionId;

/// RAII: sends `Unregister` on drop, regardless of how the task ended.
pub struct ConnGuard {
    id: ConnectionId,
    tx: ServiceCmdTxAsync,
}

impl ConnGuard {
    pub fn new(id: ConnectionId, tx: ServiceCmdTxAsync) -> Self {
        Self { id, tx }
    }
}

impl Drop for ConnGuard {
    fn drop(&mut self) {
        tracing::debug!(conn = %self.id, "ConnGuard dropping → Unregister");
        let msg = ServiceCommand::Unregister { conn: self.id };
        match self.tx.try_send(msg) {
            Ok(()) => {}
            Err(TrySendError::Full(msg)) => {
                // Backpressure: Drop can't `.await`, so spawn a fallback.
                // `tokio::spawn` panics if no runtime is active (e.g. guard
                // dropped during final teardown after the runtime is gone).
                // Probe the handle first and swallow if there's nothing to
                // schedule onto — the Service is about to die anyway.
                let tx = self.tx.clone();
                let id = self.id;
                match tokio::runtime::Handle::try_current() {
                    Ok(_) => {
                        tracing::warn!(
                            conn = %id,
                            "Unregister channel full, spawning fallback",
                        );
                        tokio::spawn(async move {
                            let _ = tx.send(msg).await;
                        });
                    }
                    Err(_) => {
                        tracing::warn!(
                            conn = %id,
                            "Unregister dropped: channel full, no runtime for fallback",
                        );
                    }
                }
            }
            Err(TrySendError::Disconnected(_)) => {
                tracing::debug!(conn = %self.id, "Unregister dropped: Service down");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::channel::service_channel;
    use lib_protocol::identifiers::{IdUuid, UserId};

    fn conn_id() -> ConnectionId {
        ConnectionId::new(UserId::new_v4())
    }

    #[tokio::test]
    async fn drop_sends_unregister() {
        let (tx, mut rx) = service_channel(16);
        let id = conn_id();

        {
            let _guard = ConnGuard::new(id, tx);
            // dropped at end of scope
        }

        // `ServiceCommand` has no `Debug`, so match without `{other:?}`.
        match rx.recv().await {
            Ok(ServiceCommand::Unregister { conn }) => assert_eq!(conn, id),
            Ok(_) => panic!("expected Unregister, got a different ServiceCommand variant"),
            Err(_) => panic!("channel closed before Unregister"),
        }
    }

    #[tokio::test]
    async fn drop_with_closed_channel_does_not_panic() {
        // `service_channel` is not generic — no turbofish.
        let (tx, rx) = service_channel(16);
        drop(rx); // receiver gone → channel closed

        let id = conn_id();
        let _guard = ConnGuard::new(id, tx);
        // Drop runs at end of scope: try_send → Disconnected → swallowed.
        // Reaching here without a panic is the assertion.
    }

    #[tokio::test]
    async fn drop_when_channel_full_falls_back_to_async_send() {
        // Capacity 1. Fill it, then drop the guard: try_send fails with Full,
        // fallback spawn runs, and the second message eventually lands.
        let (tx, mut rx) = service_channel(1);

        assert!(
            tx.try_send(ServiceCommand::Unregister { conn: conn_id() })
                .is_ok()
        );

        let id = conn_id();
        {
            let _guard = ConnGuard::new(id, tx);
            // dropped here → try_send Full → tokio::spawn fallback
        }

        // First message: the one we manually sent.
        let _ = rx.recv().await;

        // Second message: the one ConnGuard's fallback spawned.
        match tokio::time::timeout(std::time::Duration::from_secs(1), rx.recv()).await {
            Ok(Ok(ServiceCommand::Unregister { conn })) => assert_eq!(conn, id),
            Ok(Ok(_)) => panic!("expected Unregister, got a different ServiceCommand variant"),
            Ok(Err(_)) => panic!("channel closed while waiting for fallback Unregister"),
            Err(_) => panic!("timeout waiting for fallback Unregister"),
        }
    }
}
