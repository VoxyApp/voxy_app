use lib_protocol::handler::Handler;
use lib_quic::stream::{QuicStream, reset_code};
use tracing::{debug, warn};

use crate::command::{ConnectionCommand, StreamFinished};
use crate::connection::Connection;
use crate::error::{Error, Result};
use crate::role::ServiceRole;

impl<S: ServiceRole> Handler for Connection<S> {
    type Error = Error;
    type Message = ConnectionCommand<S>;

    /// Intercepts `OpenStream` (the only command that needs the QUIC session)
    /// and delegates every other command to [`ConnectionCore::handle`].
    ///
    /// `OpenStream` is the only command that cannot be tested without a live
    /// session — everything else lives in `ConnectionCore` and is unit-tested
    /// there. Keeping the delegation explicit means a new `ConnectionCommand`
    /// variant will not silently bypass the testable path: either it is added
    /// here (and needs a session) or it goes through `core.handle` (and gets
    /// a test).
    #[tracing::instrument(
        skip_all,
        fields(
            conn = %self.id,
            msg = ?std::mem::discriminant(&msg),
        ),
    )]
    async fn handle(&mut self, msg: ConnectionCommand<S>) -> Result<bool> {
        match msg {
            ConnectionCommand::OpenStream { kind, stream_id } => {
                self.open_one(kind, stream_id).await;
                Ok(false)
            }
            other => self.core.handle(other).await,
        }
    }

    async fn receive(&mut self) -> Result<Option<ConnectionCommand<S>>> {
        let Self { core, session, .. } = self;
        tokio::select! {
            accept = QuicStream::accept_bi_raw(session) => match accept {
                Ok((prefix, mut send, _recv)) => {
                    warn!(
                        conn = %core.id,
                        stream_id = %prefix.id,
                        kind = %prefix.kind,
                        "post-handshake stream, closing",
                    );
                    let _ = send.reset(reset_code::REQUEST_CANCELLED);
                    Ok(Some(ConnectionCommand::Shutdown))
                }
                Err(e) => {
                    debug!("accept_bi ended: {e}");
                    Ok(None)
                }
            },
            Some(joined) = core.tasks.join_next(), if !core.tasks.is_empty() => match joined {
                Ok((stream_id, kind)) => Ok(Some(ConnectionCommand::StreamFinished(
                    StreamFinished { stream_id, kind },
                ))),
                Err(e) => Ok(Some(ConnectionCommand::WorkerPanic(e))),
            },
            cmd = core.cmd_rx.recv() => match cmd {
                Ok(c) => Ok(Some(c)),
                Err(_) => Ok(None),
            }
        }
    }

    async fn on_open(&mut self) {
        debug!(conn = %self.id, "connection opened");
        self.spawn_control();
        self.open_streams().await;
    }

    async fn on_shutdown(&mut self) {
        debug!(conn = %self.id, "shutdown");
        self.tasks.shutdown().await;
        self.session.close(reset_code::NO_ERROR, b"shutdown");
    }
}
