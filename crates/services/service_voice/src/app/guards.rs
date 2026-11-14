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
        let msg = ServiceCommand::Unregister { conn: self.id };
        match self.tx.try_send(msg) {
            Ok(()) => {}
            Err(TrySendError::Full(msg)) => {
                // backpressure — spawn fallback, Drop can't `.await`
                let tx = self.tx.clone();
                tokio::spawn(async move {
                    let _ = tx.send(msg).await;
                });
            }
            Err(TrySendError::Disconnected(_)) => {
                // Service already down — swallow.
            }
        }
    }
}
