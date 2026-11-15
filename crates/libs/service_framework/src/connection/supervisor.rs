use lib_protocol::handler::Handler;
use lib_quic::stream::{QuicStream, TopologyEffect, reset_code};
use tracing::{debug, error, info, warn};

use crate::command::{ConnectionCommand, StreamFinished};
use crate::connection::Connection;
use crate::error::{Error, Result};
use crate::event::StreamEvent;
use crate::role::ServiceRole;

impl<S: ServiceRole> Handler for Connection<S> {
    type Error = Error;
    type Message = ConnectionCommand<S>;

    async fn handle(&mut self, msg: ConnectionCommand<S>) -> Result<bool> {
        match msg {
            ConnectionCommand::StreamFinished(StreamFinished { stream_id, kind }) => {
                self.slots.remove(&stream_id);
                self.orchestrator.stream_closed(self.id, stream_id);
                match self.group.remove(stream_id) {
                    TopologyEffect::MasterClosed { children } => {
                        info!(conn = %self.id, %stream_id, n_children = children.len(), "master closed");
                        for child in children {
                            if let Some(slot) = self.slots.remove(&child) {
                                let _ = slot.tx.try_send(StreamEvent::Close);
                            }
                            self.orchestrator.stream_closed(self.id, child);
                        }
                        self.tasks.shutdown().await;
                        Ok(true)
                    }
                    TopologyEffect::ChildClosed { info } => {
                        debug!(conn = %self.id, stream_id = %info.id, kind = %info.kind, "child closed");
                        if let Some(master_id) = self.group.master() {
                            if let Some(slot) = self.slots.get(&master_id) {
                                let _ = slot.tx.try_send(StreamEvent::ChildClosed {
                                    stream_id: info.id,
                                    kind: info.kind,
                                });
                            }
                        }
                        Ok(false)
                    }
                    TopologyEffect::Unknown => {
                        debug!(conn = %self.id, %stream_id, "unknown stream");
                        Ok(false)
                    }
                }
            }
            ConnectionCommand::WorkerPanic(e) => {
                error!(conn = %self.id, "panic: {e}");
                Ok(true)
            }
            ConnectionCommand::Dispatch { stream_id, event } => {
                if let Some(slot) = self.slots.get(&stream_id) {
                    let _ = slot.tx.try_send(event);
                } else {
                    debug!(conn = %self.id, %stream_id, "dispatch to unknown");
                }
                Ok(false)
            }
            ConnectionCommand::OpenStream { kind, stream_id } => {
                self.open_one(kind, stream_id).await;
                Ok(false)
            }
            ConnectionCommand::CloseStream { stream_id } => {
                if let Some(slot) = self.slots.remove(&stream_id) {
                    let _ = slot.tx.try_send(StreamEvent::Close);
                }
                Ok(false)
            }
            ConnectionCommand::Kick { reason } => {
                info!(conn = %self.id, ?reason, "kick");
                Ok(true)
            }
            ConnectionCommand::UpdateAuth { perm_mask } => {
                self.state.modify(|s| S::update_perm_mask(s, perm_mask));
                Ok(false)
            }
            ConnectionCommand::Shutdown => Ok(true),
        }
    }

    async fn receive(&mut self) -> Result<Option<ConnectionCommand<S>>> {
        let Self {
            tasks,
            cmd_rx,
            session,
            ..
        } = self;
        tokio::select! {
            accept = QuicStream::accept_bi_raw(session) => match accept {
                Ok((prefix, mut send, _recv)) => {
                    warn!(conn = %self.id, stream_id = %prefix.id, kind = %prefix.kind, "post-handshake stream, closing");
                    let _ = send.reset(reset_code::REQUEST_CANCELLED);
                    Ok(Some(ConnectionCommand::Shutdown))
                }
                Err(e) => { debug!("accept_bi ended: {e}"); Ok(None) }
            },
            Some(joined) = tasks.join_next(), if !tasks.is_empty() => match joined {
                Ok((stream_id, kind)) => Ok(Some(ConnectionCommand::StreamFinished(StreamFinished { stream_id, kind }))),
                Err(e) => Ok(Some(ConnectionCommand::WorkerPanic(e))),
            },
            cmd = cmd_rx.recv() => match cmd {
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
