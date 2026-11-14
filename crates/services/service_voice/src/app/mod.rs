use crate::Error;
use crate::Result;
use lib_protocol::ResumeHash;
use lib_protocol::handler::Handler;
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::StateReader;
use lib_services::stream_type::StreamType;
use rustc_hash::FxHashMap;
use std::time::Instant;
use tracing::{debug, warn};

mod channel;
mod client;
mod command;
mod connection;
mod event;
mod guards;
mod handshake;
mod ids;
mod state;
mod streams;

pub use channel::{
    ConnCmdRxAsync, ConnCmdTxAsync, ServiceCmdRx, ServiceCmdRxAsync, ServiceCmdTx,
    ServiceCmdTxAsync, StreamEventRx, StreamEventTx,
};
pub use client::ServiceClient;
pub use command::{ConnectionCommand, RegisterOutcome, ServiceCommand, StreamFinished};
pub use connection::{Connection, InnerState};
pub use event::{InboundMessage, OutboundMessage, StreamEvent};
pub use guards::ConnGuard;
pub use handshake::handle_connection;
pub use ids::StreamBudget;
pub use state::{ConnectionPhase, ConnectionState};

// ---- registry ----

pub struct ConnectionHandle {
    pub state: StateReader<ConnectionState>,
    pub budget: StreamBudget,
    pub tx: ConnCmdTxAsync,
    pub streams: FxHashMap<StreamId, StreamType>,
}

pub struct ServiceState {
    connections: FxHashMap<ConnectionId, ConnectionHandle>,
    resume: FxHashMap<ResumeHash, (ConnectionId, Instant)>,
}

impl ServiceState {
    pub fn new() -> Self {
        Self {
            connections: FxHashMap::default(),
            resume: FxHashMap::default(),
        }
    }

    fn register(
        &mut self,
        state: StateReader<ConnectionState>,
        budget: StreamBudget,
        resume_hash: Option<ResumeHash>,
        conn_tx: ConnCmdTxAsync,
    ) -> Result<RegisterOutcome> {
        let conn_id = state.get().id;

        if self.connections.contains_key(&conn_id) {
            return Err(Error::Internal(format!(
                "connection already registered: {conn_id}"
            )));
        }

        self.connections.insert(
            conn_id,
            ConnectionHandle {
                state,
                budget,
                tx: conn_tx,
                streams: FxHashMap::default(),
            },
        );

        if let Some(h) = resume_hash {
            self.resume.insert(h, (conn_id, Instant::now()));
        }

        let resume_secret = lib_protocol::ResumeSecret::generate()
            .map_err(|e| Error::Internal(format!("resume gen: {e:?}")))?;

        Ok(RegisterOutcome {
            resume_secret,
            resumed: false,
        })
    }

    fn unregister(&mut self, id: ConnectionId) {
        self.connections.remove(&id);
        // resume entries kept for TTL; cleanup handled by a future Tick.
    }

    fn stream_opened(&mut self, id: ConnectionId, stream_id: StreamId, ty: StreamType) {
        if let Some(h) = self.connections.get_mut(&id) {
            h.streams.insert(stream_id, ty);
        }
    }

    fn stream_closed(&mut self, id: ConnectionId, stream_id: StreamId) {
        if let Some(h) = self.connections.get_mut(&id) {
            h.streams.remove(&stream_id);
        }
    }
}

pub struct ServiceHandle {
    handle: tokio::task::JoinHandle<()>,
}

impl ServiceHandle {
    pub async fn wait(self) -> Result<()> {
        self.handle
            .await
            .map_err(|e| Error::Internal(format!("service join: {e}")))
    }
}

pub struct Service {
    state: ServiceState,
    cmd_rx: ServiceCmdRxAsync,
}

impl Service {
    pub fn new(size: usize) -> (Self, ServiceCmdTxAsync) {
        let (cmd_tx, cmd_rx) = crossfire::mpsc::bounded_async(size);
        (
            Self {
                state: ServiceState::new(),
                cmd_rx,
            },
            cmd_tx,
        )
    }

    pub fn spawn(self) -> ServiceHandle {
        ServiceHandle {
            handle: tokio::spawn(self.run_loop()),
        }
    }
}

impl Handler for Service {
    type Error = Error;
    type Message = ServiceCommand;

    async fn handle(&mut self, message: Self::Message) -> Result<bool> {
        match message {
            ServiceCommand::Register {
                state,
                budget,
                resume_hash,
                conn_tx,
                resp,
            } => {
                let res = self.state.register(state, budget, resume_hash, conn_tx);
                let _ = resp.send(res);
                Ok(false)
            }
            ServiceCommand::Unregister { conn } => {
                self.state.unregister(conn);
                Ok(false)
            }
            ServiceCommand::StreamOpened {
                conn,
                stream_id,
                ty,
            } => {
                self.state.stream_opened(conn, stream_id, ty);
                Ok(false)
            }
            ServiceCommand::StreamClosed { conn, stream_id } => {
                self.state.stream_closed(conn, stream_id);
                Ok(false)
            }
            ServiceCommand::Inbound { conn, msg } => {
                let Some(handle) = self.state.connections.get(&conn) else {
                    warn!(conn = %conn, "inbound for unknown connection");
                    return Ok(false);
                };
                let snap = handle.state.get();
                debug!(
                    conn = %conn,
                    user_id = ?snap.user_id,
                    perm_mask = &snap.perm_mask.to_hex(),
                    phase = ?snap.phase,
                    "inbound (not routed): {:?}",
                    std::mem::discriminant(&msg)
                );
                Ok(false)
            }
            ServiceCommand::Shutdown => Ok(true),
        }
    }

    async fn receive(&mut self) -> Result<Option<Self::Message>> {
        match self.cmd_rx.recv().await {
            Ok(msg) => Ok(Some(msg)),
            Err(_) => Ok(None),
        }
    }

    async fn on_open(&mut self) {
        debug!("service opened");
    }

    async fn on_close(&mut self) {
        debug!("service closed");
    }

    async fn on_error(&mut self, error: Self::Error) -> bool {
        warn!("service error: {error}");
        false
    }
}
