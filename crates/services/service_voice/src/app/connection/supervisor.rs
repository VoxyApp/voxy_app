use lib_protocol::handler::Handler;
use lib_quic::stream::QuicStream;
use tracing::{debug, error, warn};

use crate::Error;
use crate::Result;
use crate::app::command::{ConnectionCommand, StreamFinished};
use crate::app::connection::Connection;
use crate::app::state::ConnectionPhase;

impl Handler for Connection {
    type Error = Error;
    type Message = ConnectionCommand;

    async fn handle(&mut self, message: Self::Message) -> Result<bool> {
        match message {
            ConnectionCommand::AcceptStream { ty, send, recv } => {
                if let Err(e) = self.open_stream(ty, send, recv) {
                    warn!(conn = %self.id, "reject stream {ty:?}: {e}");
                }
                Ok(false)
            }
            ConnectionCommand::StreamFinished(StreamFinished { key, ty }) => {
                self.slots.remove(&key);
                self.service.stream_closed(self.id, key);
                debug!(conn = %self.id, key = key.0, ty = ?ty, "stream closed");
                Ok(false)
            }
            ConnectionCommand::WorkerPanic(join_err) => {
                error!(conn = %self.id, "worker panicked: {join_err}");
                Ok(true)
            }
            ConnectionCommand::Dispatch { key, event } => {
                if let Some(slot) = self.slots.get(&key) {
                    if let Err(e) = slot.tx.try_send(event) {
                        warn!(conn = %self.id, key = key.0, "dispatch failed: {e}");
                    }
                } else {
                    debug!(conn = %self.id, key = key.0, "dispatch to unknown stream, dropped");
                }
                Ok(false)
            }
            ConnectionCommand::Shutdown => Ok(true),
        }
    }

    async fn receive(&mut self) -> Result<Option<Self::Message>> {
        let Self {
            tasks,
            cmd_rx,
            session,
            ..
        } = self;

        tokio::select! {
            accept = QuicStream::accept_bi_with_type(session) => {
                match accept {
                    Ok((ty, send, recv)) => Ok(Some(ConnectionCommand::AcceptStream { ty, send, recv })),
                    Err(e) => {
                        debug!("accept_bi ended: {e}");
                        Ok(None)
                    }
                }
            }
            Some(joined) = tasks.join_next(), if !tasks.is_empty() => {
                match joined {
                    Ok((key, ty)) => Ok(Some(ConnectionCommand::StreamFinished(
                        StreamFinished { key, ty },
                    ))),
                    Err(join_err) => Ok(Some(ConnectionCommand::WorkerPanic(join_err))),
                }
            }
            cmd = cmd_rx.recv() => {
                match cmd {
                    Ok(c) => Ok(Some(c)),
                    Err(_) => Ok(None),
                }
            }
        }
    }

    async fn on_open(&mut self) {
        debug!(conn = %self.id, "connection opened");
    }

    async fn on_close(&mut self) {
        debug!(conn = %self.id, "connection closed");
    }

    async fn on_shutdown(&mut self) {
        debug!(conn = %self.id, "connection shutting down");
        self.state.modify(|s| s.phase = ConnectionPhase::Closing);
        self.tasks.shutdown().await;
        self.session.close(0u32.into(), b"shutdown");
    }
}
