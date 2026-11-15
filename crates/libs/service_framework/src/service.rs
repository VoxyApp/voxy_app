use std::time::Instant;

use lib_protocol::ResumeHash;
use lib_protocol::handler::Handler;
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::StateReader;
use lib_quic::stream::Kind;
use rustc_hash::FxHashMap;
use tracing::{debug, warn};

use crate::action::{Action, DispatchTarget};
use crate::channel::{ConnCmdTx, OrchCmdRx};
use crate::command::{ConnectionCommand, OrchestratorCommand, RegisterOutcome};
use crate::error::{Error, Result};
use crate::event::{InboundMessage, OutboundMessage, StreamEvent};
use crate::orchestrator::OrchestratorLogic;
use crate::role::{ServiceRole, StreamBudget};

pub struct ConnectionHandle<S: ServiceRole> {
    pub state: StateReader<S::State>,
    pub budget: StreamBudget,
    pub tx: ConnCmdTx<S>,
    pub control_stream_id: StreamId,
    pub streams: FxHashMap<StreamId, Kind>,
}

pub struct ServiceState<S: ServiceRole> {
    pub connections: FxHashMap<ConnectionId, ConnectionHandle<S>>,
    pub resume: FxHashMap<ResumeHash, (ConnectionId, Instant)>,
}

impl<S: ServiceRole> ServiceState<S> {
    pub fn new() -> Self {
        Self {
            connections: FxHashMap::default(),
            resume: FxHashMap::default(),
        }
    }

    fn register(
        &mut self,
        conn_id: ConnectionId,
        state: StateReader<S::State>,
        budget: StreamBudget,
        resume_hash: Option<ResumeHash>,
        conn_tx: ConnCmdTx<S>,
        control_stream_id: StreamId,
    ) -> bool {
        if self.connections.contains_key(&conn_id) {
            warn!(conn = %conn_id, "duplicate connection");
            return false;
        }
        self.connections.insert(
            conn_id,
            ConnectionHandle {
                state,
                budget,
                tx: conn_tx,
                control_stream_id,
                streams: FxHashMap::default(),
            },
        );
        if let Some(h) = resume_hash {
            self.resume.insert(h, (conn_id, Instant::now()));
        }
        false // resumed=false until resume is implemented
    }

    fn unregister(&mut self, conn_id: ConnectionId) {
        self.connections.remove(&conn_id);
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

pub struct Service<S: ServiceRole, L: OrchestratorLogic<S>> {
    state: ServiceState<S>,
    orch_state: S::OrchestratorState,
    cmd_rx: OrchCmdRx<S>,
    _logic: std::marker::PhantomData<L>,
}

impl<S: ServiceRole, L: OrchestratorLogic<S>> Service<S, L> {
    pub fn new(cmd_rx: OrchCmdRx<S>) -> Self {
        Self {
            state: ServiceState::new(),
            orch_state: S::new_orchestrator_state(),
            cmd_rx,
            _logic: std::marker::PhantomData,
        }
    }

    pub fn spawn(self) -> ServiceHandle {
        ServiceHandle {
            handle: tokio::spawn(self.run_loop()),
        }
    }

    fn run_actions(&mut self, actions: Vec<Action<S>>) {
        for action in actions {
            self.execute(action);
        }
    }

    fn execute(&mut self, action: Action<S>) {
        match action {
            Action::SendControl { target, event } => match target {
                DispatchTarget::One(conn) => {
                    if let Some(h) = self.state.connections.get(&conn) {
                        let _ = h.tx.try_send(ConnectionCommand::Dispatch {
                            stream_id: h.control_stream_id,
                            event: StreamEvent::Outbound(OutboundMessage::Control(event)),
                        });
                    }
                }
                DispatchTarget::All => {
                    for h in self.state.connections.values() {
                        let _ = h.tx.try_send(ConnectionCommand::Dispatch {
                            stream_id: h.control_stream_id,
                            event: StreamEvent::Outbound(OutboundMessage::Control(event.clone())),
                        });
                    }
                }
            },
            Action::SendStream {
                conn,
                stream_id,
                event,
            } => {
                if let Some(h) = self.state.connections.get(&conn) {
                    let _ = h.tx.try_send(ConnectionCommand::Dispatch {
                        stream_id,
                        event: StreamEvent::Outbound(OutboundMessage::Stream(event)),
                    });
                }
            }
            Action::OpenStream {
                conn,
                kind,
                stream_id,
            } => {
                if let Some(h) = self.state.connections.get(&conn) {
                    let _ =
                        h.tx.try_send(ConnectionCommand::OpenStream { kind, stream_id });
                }
            }
            Action::CloseStream { conn, stream_id } => {
                if let Some(h) = self.state.connections.get(&conn) {
                    let _ = h.tx.try_send(ConnectionCommand::CloseStream { stream_id });
                }
            }
            Action::Kick { conn, reason } => {
                if let Some(h) = self.state.connections.get(&conn) {
                    let _ = h.tx.try_send(ConnectionCommand::Kick { reason });
                }
            }
            Action::UpdateAuth { conn, perm_mask } => {
                if let Some(h) = self.state.connections.get(&conn) {
                    let _ = h.tx.try_send(ConnectionCommand::UpdateAuth { perm_mask });
                }
            }
        }
    }
}

impl<S: ServiceRole, L: OrchestratorLogic<S>> Handler for Service<S, L> {
    type Error = Error;
    type Message = OrchestratorCommand<S>;

    async fn receive(&mut self) -> Result<Option<Self::Message>> {
        Ok(self.cmd_rx.recv().await.ok())
    }

    async fn handle(&mut self, msg: OrchestratorCommand<S>) -> Result<bool> {
        match msg {
            OrchestratorCommand::Register {
                conn_id,
                state,
                budget,
                resume_hash,
                conn_tx,
                control_stream_id,
                resp,
            } => {
                let resumed = self.state.register(
                    conn_id,
                    state,
                    budget,
                    resume_hash,
                    conn_tx,
                    control_stream_id,
                );
                let _ = resp.send(Ok(RegisterOutcome { resumed }));
                Ok(false)
            }
            OrchestratorCommand::PeerConnected { conn, auth, addr } => {
                debug!(%conn, "service: peer connected");
                let actions = L::on_peer_connected(&mut self.orch_state, conn, auth, addr);
                self.run_actions(actions);
                Ok(false)
            }
            OrchestratorCommand::PeerDisconnected { conn, reason } => {
                debug!(%conn, ?reason, "service: peer disconnected");
                self.state.unregister(conn);
                let actions = L::on_peer_disconnected(&mut self.orch_state, conn, reason);
                self.run_actions(actions);
                Ok(false)
            }
            OrchestratorCommand::StreamOpened {
                conn,
                stream_id,
                kind,
            } => {
                if let Some(h) = self.state.connections.get_mut(&conn) {
                    h.streams.insert(stream_id, kind);
                }
                let actions = L::on_stream_opened(&mut self.orch_state, conn, stream_id, kind);
                self.run_actions(actions);
                Ok(false)
            }
            OrchestratorCommand::StreamClosed { conn, stream_id } => {
                if let Some(h) = self.state.connections.get_mut(&conn) {
                    h.streams.remove(&stream_id);
                }
                let actions = L::on_stream_closed(&mut self.orch_state, conn, stream_id);
                self.run_actions(actions);
                Ok(false)
            }
            OrchestratorCommand::Inbound {
                conn,
                stream_id,
                msg,
            } => {
                let actions = match msg {
                    InboundMessage::Control(cmd) => {
                        L::on_control_command(&mut self.orch_state, conn, cmd)
                    }
                    InboundMessage::Stream {
                        stream_id: sid,
                        cmd,
                    } => L::on_stream_command(&mut self.orch_state, conn, sid, cmd),
                };
                let _ = stream_id;
                self.run_actions(actions);
                Ok(false)
            }
            OrchestratorCommand::Internal(event) => {
                let actions = L::on_internal(&mut self.orch_state, event);
                self.run_actions(actions);
                Ok(false)
            }
            OrchestratorCommand::Shutdown => Ok(true),
        }
    }

    async fn on_close(&mut self) {
        debug!("service: closed");
    }
}
