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
            ConnectionCommand::StreamFinished(StreamFinished { stream_id, ty }) => {
                self.slots.remove(&stream_id);
                self.service.stream_closed(self.id, stream_id);
                debug!(conn = %self.id, stream_id = %stream_id, ty = ?ty, "stream closed");
                Ok(false)
            }
            ConnectionCommand::WorkerPanic(join_err) => {
                error!(conn = %self.id, "worker panicked: {join_err}");
                Ok(true)
            }
            ConnectionCommand::Dispatch { stream_id, event } => {
                if let Some(slot) = self.slots.get(&stream_id) {
                    if let Err(e) = slot.tx.try_send(event) {
                        warn!(conn = %self.id, stream_id = %stream_id, "dispatch failed: {e}");
                    }
                } else {
                    debug!(
                        conn = %self.id,
                        stream_id = %stream_id,
                        "dispatch to unknown stream, dropped",
                    );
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
            // Server-opens model: any client-initiated stream after handshake
            // is a protocol violation. Reset it and shut the connection down.
            accept = QuicStream::accept_bi_raw(session) => {
                match accept {
                    Ok((prefix, mut send, _recv)) => {
                        warn!(
                            conn = %self.id,
                            stream_id = %prefix.id,
                            kind = %prefix.kind,
                            "client-initiated stream after handshake, closing",
                        );
                        let _ = send.reset(8); // REQUEST_CANCELLED
                        Ok(Some(ConnectionCommand::Shutdown))
                    }
                    Err(e) => {
                        debug!("accept_bi ended: {e}");
                        Ok(None)
                    }
                }
            }
            Some(joined) = tasks.join_next(), if !tasks.is_empty() => {
                match joined {
                    Ok((stream_id, ty)) => Ok(Some(ConnectionCommand::StreamFinished(
                        StreamFinished { stream_id, ty },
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
        self.open_streams().await;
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
