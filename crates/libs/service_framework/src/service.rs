use std::time::Instant;

use lib_protocol::ResumeHash;
use lib_protocol::handler::Handler;
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::StateReader;
use rustc_hash::FxHashMap;
use tracing::{debug, instrument, warn};

use crate::action::{Action, DispatchTarget};
use crate::channel::{ConnCmdTx, OrchCmdRx};
use crate::command::{ConnectionCommand, OrchestratorCommand, RegisterOutcome};
use crate::error::{Error, Result};
use crate::event::{InboundMessage, OutboundMessage, StreamEvent};
use crate::orchestrator::OrchestratorLogic;
use crate::role::{ServiceRole, StreamBudget};

/// What `ServiceState` keeps per live connection.
///
/// `Connection` (in `connection/mod.rs`) is the single source of truth for
/// streams — it owns `slots` and `StreamGroup`. This handle only carries
/// what the orchestrator needs to *reach* the connection: its command
/// channel, control stream id, and current auth state.
pub struct ConnectionHandle<S: ServiceRole> {
    pub state: StateReader<S::State>,
    pub budget: StreamBudget,
    pub tx: ConnCmdTx<S>,
    pub control_stream_id: StreamId,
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

    /// Snapshot of what this service currently holds. Cheap (`O(1)`).
    pub fn stats(&self) -> ServiceStats {
        ServiceStats {
            connections: self.connections.len(),
            resume_entries: self.resume.len(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ServiceStats {
    pub connections: usize,
    pub resume_entries: usize,
}

pub struct ServiceHandle {
    handle: tokio::task::JoinHandle<()>,
}

impl ServiceHandle {
    pub async fn wait(self) -> Result<()> {
        self.handle.await.map_err(Error::from)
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

    /// Apply a batch of `Action`s from one `OrchestratorLogic` callback.
    /// Logs the batch size so incident triage can see "how many actions
    /// did the orchestrator want" without grepping effects.
    fn run_actions(&mut self, actions: Vec<Action<S>>) {
        if actions.is_empty() {
            return;
        }
        debug!(n = actions.len(), "executing actions");
        for action in actions {
            self.execute(action);
        }
    }

    fn send_control(&self, conn: ConnectionId, event: &S::ControlOut) {
        if let Some(h) = self.state.connections.get(&conn) {
            let _ = h.tx.try_send(ConnectionCommand::Dispatch {
                stream_id: h.control_stream_id,
                event: StreamEvent::Outbound(OutboundMessage::Control(event.clone())),
            });
        } else {
            debug!(conn = %conn, "send control: unknown connection");
        }
    }

    fn execute(&mut self, action: Action<S>) {
        match action {
            Action::SendControl { target, event } => match target {
                DispatchTarget::One(conn) => self.send_control(conn, &event),
                DispatchTarget::Many(conns) => {
                    for conn in conns {
                        self.send_control(conn, &event);
                    }
                }
                DispatchTarget::All => {
                    let targets: Vec<_> = self.state.connections.values().collect();
                    for h in targets {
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
                } else {
                    debug!(conn = %conn, %stream_id, "send stream: unknown connection");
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
                } else {
                    debug!(conn = %conn, %stream_id, "open stream: unknown connection");
                }
            }
            Action::CloseStream { conn, stream_id } => {
                if let Some(h) = self.state.connections.get(&conn) {
                    let _ = h.tx.try_send(ConnectionCommand::CloseStream { stream_id });
                } else {
                    debug!(conn = %conn, %stream_id, "close stream: unknown connection");
                }
            }
            Action::Kick { conn, reason } => {
                if let Some(h) = self.state.connections.get(&conn) {
                    let _ = h.tx.try_send(ConnectionCommand::Kick { reason });
                } else {
                    debug!(conn = %conn, "kick: unknown connection");
                }
            }
            Action::UpdateAuth { conn, perm_mask } => {
                if let Some(h) = self.state.connections.get(&conn) {
                    let _ = h.tx.try_send(ConnectionCommand::UpdateAuth { perm_mask });
                } else {
                    debug!(conn = %conn, "update auth: unknown connection");
                }
            }
        }
    }

    fn msg_conn(msg: &OrchestratorCommand<S>) -> Option<ConnectionId> {
        match msg {
            OrchestratorCommand::Register { conn_id, .. } => Some(*conn_id),
            OrchestratorCommand::PeerConnected { conn, .. } => Some(*conn),
            OrchestratorCommand::PeerDisconnected { conn, .. } => Some(*conn),
            OrchestratorCommand::StreamOpened { conn, .. } => Some(*conn),
            OrchestratorCommand::StreamClosed { conn, .. } => Some(*conn),
            OrchestratorCommand::Inbound { conn, .. } => Some(*conn),
            OrchestratorCommand::Internal(_) | OrchestratorCommand::Shutdown => None,
        }
    }
}

/// `Display` wrapper for the `conn` field in the handle span. Renders
/// `Some(cid)` as `cid` (matching `Connection::handle`) and `None` as
/// `-`. The raw `Option<ConnectionId>` would `Debug`-print as
/// `Some(ConnectionId { user_id: ..., session_id: "<redacted>" })`,
/// which is noisy and inconsistent with other spans.
fn fmt_conn(conn: Option<ConnectionId>) -> impl std::fmt::Display {
    struct W(Option<ConnectionId>);
    impl std::fmt::Display for W {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match &self.0 {
                Some(c) => write!(f, "{c}"),
                None => f.write_str("-"),
            }
        }
    }
    W(conn)
}

impl<S: ServiceRole, L: OrchestratorLogic<S>> Handler for Service<S, L> {
    type Error = Error;
    type Message = OrchestratorCommand<S>;

    async fn receive(&mut self) -> Result<Option<Self::Message>> {
        Ok(self.cmd_rx.recv().await.ok())
    }

    #[instrument(
        skip_all,
        fields(conn = %fmt_conn(Self::msg_conn(&msg)), msg = ?std::mem::discriminant(&msg)),
    )]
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
                // `Connection` is the source of truth for live streams — it
                // already tracks them in `slots`. No duplicate bookkeeping
                // here; just forward to the orchestrator.
                let actions = L::on_stream_opened(&mut self.orch_state, conn, stream_id, kind);
                self.run_actions(actions);
                Ok(false)
            }
            OrchestratorCommand::StreamClosed { conn, stream_id } => {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DisconnectReason;
    use crate::channel::{conn_channel, orchestrator_channel};
    use crate::testing::{
        MockControlOut, MockLogic, MockRole, MockStreamEvent, auth, base_state, conn_id,
    };
    use lib_protocol::PermMask;
    use lib_protocol::state::StateHandle;
    use lib_quic::stream::Kind;

    type S = MockRole;
    type L = MockLogic;

    fn make_service() -> Service<S, L> {
        let (_tx, rx) = orchestrator_channel::<S>(1);
        Service::<S, L>::new(rx)
    }

    fn insert_conn(
        service: &mut Service<S, L>,
        cid: ConnectionId,
        control_stream_id: StreamId,
    ) -> crate::channel::ConnCmdRx<S> {
        let (tx, rx) = conn_channel::<S>();
        let mut st = base_state();
        st.id = cid; // keep state.id aligned with the map key
        let state_handle = StateHandle::new(st);
        let (_writer, reader) = state_handle.split();
        service.state.connections.insert(
            cid,
            ConnectionHandle {
                state: reader,
                budget: StreamBudget::new(),
                tx,
                control_stream_id,
            },
        );
        rx
    }

    #[tokio::test]
    async fn execute_send_control_one() {
        let mut service = make_service();
        let cid = conn_id();
        let control_id = StreamId::new(7);
        let mut rx = insert_conn(&mut service, cid, control_id);

        service.execute(Action::SendControl {
            target: DispatchTarget::One(cid),
            event: MockControlOut(99),
        });

        match rx.recv().await.unwrap() {
            ConnectionCommand::Dispatch { stream_id, event } => {
                assert_eq!(stream_id, control_id);
                match event {
                    StreamEvent::Outbound(OutboundMessage::Control(MockControlOut(99))) => {}
                    _ => panic!("expected Control(MockControlOut(99))"),
                }
            }
            _ => panic!("expected Dispatch"),
        }
    }

    #[tokio::test]
    async fn execute_send_control_one_unknown_conn_is_noop() {
        let mut service = make_service();
        service.execute(Action::SendControl {
            target: DispatchTarget::One(conn_id()),
            event: MockControlOut(1),
        });
    }

    #[tokio::test]
    async fn execute_send_control_many() {
        let mut service = make_service();
        let a = conn_id();
        let b = conn_id();
        let c = conn_id();
        let mut rx_a = insert_conn(&mut service, a, StreamId::new(1));
        let mut rx_b = insert_conn(&mut service, b, StreamId::new(2));
        let mut rx_c = insert_conn(&mut service, c, StreamId::new(3));

        // Send to a and c only — b must not receive.
        service.execute(Action::SendControl {
            target: DispatchTarget::Many(vec![a, c]),
            event: MockControlOut(11),
        });

        for rx in [&mut rx_a, &mut rx_c] {
            match rx.recv().await.unwrap() {
                ConnectionCommand::Dispatch { event, .. } => match event {
                    StreamEvent::Outbound(OutboundMessage::Control(MockControlOut(11))) => {}
                    _ => panic!("expected Control(MockControlOut(11))"),
                },
                _ => panic!("expected Dispatch"),
            }
        }

        // b should not have received anything.
        assert!(rx_b.try_recv().is_err(), "b was not a target");
    }

    #[tokio::test]
    async fn execute_send_control_all() {
        let mut service = make_service();
        let a = conn_id();
        let b = conn_id();
        let mut rx_a = insert_conn(&mut service, a, StreamId::new(1));
        let mut rx_b = insert_conn(&mut service, b, StreamId::new(2));

        service.execute(Action::SendControl {
            target: DispatchTarget::All,
            event: MockControlOut(7),
        });

        for rx in [&mut rx_a, &mut rx_b] {
            match rx.recv().await.unwrap() {
                ConnectionCommand::Dispatch { event, .. } => match event {
                    StreamEvent::Outbound(OutboundMessage::Control(MockControlOut(7))) => {}
                    _ => panic!("expected Control(MockControlOut(7))"),
                },
                _ => panic!("expected Dispatch"),
            }
        }
    }

    #[tokio::test]
    async fn execute_send_stream() {
        let mut service = make_service();
        let cid = conn_id();
        let mut rx = insert_conn(&mut service, cid, StreamId::new(0));

        let target_stream = StreamId::new(42);
        service.execute(Action::SendStream {
            conn: cid,
            stream_id: target_stream,
            event: MockStreamEvent(0),
        });

        match rx.recv().await.unwrap() {
            ConnectionCommand::Dispatch { stream_id, event } => {
                assert_eq!(stream_id, target_stream);
                match event {
                    StreamEvent::Outbound(OutboundMessage::Stream(MockStreamEvent(0))) => {}
                    _ => panic!("expected Stream(MockStreamEvent(0))"),
                }
            }
            _ => panic!("expected Dispatch"),
        }
    }

    #[tokio::test]
    async fn execute_open_stream() {
        let mut service = make_service();
        let cid = conn_id();
        let mut rx = insert_conn(&mut service, cid, StreamId::new(0));
        let kind = Kind::new(5);
        let sid = StreamId::new(123);

        service.execute(Action::OpenStream {
            conn: cid,
            kind,
            stream_id: sid,
        });

        match rx.recv().await.unwrap() {
            ConnectionCommand::OpenStream { kind: k, stream_id } => {
                assert_eq!(k, kind);
                assert_eq!(stream_id, sid);
            }
            _ => panic!("expected OpenStream"),
        }
    }

    #[tokio::test]
    async fn execute_close_stream() {
        let mut service = make_service();
        let cid = conn_id();
        let mut rx = insert_conn(&mut service, cid, StreamId::new(0));
        let sid = StreamId::new(123);

        service.execute(Action::CloseStream {
            conn: cid,
            stream_id: sid,
        });

        match rx.recv().await.unwrap() {
            ConnectionCommand::CloseStream { stream_id } => assert_eq!(stream_id, sid),
            _ => panic!("expected CloseStream"),
        }
    }

    #[tokio::test]
    async fn execute_kick() {
        let mut service = make_service();
        let cid = conn_id();
        let mut rx = insert_conn(&mut service, cid, StreamId::new(0));

        service.execute(Action::Kick {
            conn: cid,
            reason: DisconnectReason::Kicked,
        });

        match rx.recv().await.unwrap() {
            ConnectionCommand::Kick { reason } => {
                assert_eq!(reason, DisconnectReason::Kicked)
            }
            _ => panic!("expected Kick"),
        }
    }

    #[tokio::test]
    async fn execute_update_auth() {
        let mut service = make_service();
        let cid = conn_id();
        let mut rx = insert_conn(&mut service, cid, StreamId::new(0));
        let mask = PermMask::default();

        service.execute(Action::UpdateAuth {
            conn: cid,
            perm_mask: mask.clone(),
        });

        match rx.recv().await.unwrap() {
            ConnectionCommand::UpdateAuth { perm_mask } => {
                assert_eq!(perm_mask, mask)
            }
            _ => panic!("expected UpdateAuth"),
        }
    }

    #[tokio::test]
    async fn run_actions_empty_is_noop() {
        let mut service = make_service();
        service.run_actions(vec![]);
    }

    #[tokio::test]
    async fn run_actions_dispatches_all() {
        let mut service = make_service();
        let cid = conn_id();
        let mut rx = insert_conn(&mut service, cid, StreamId::new(0));

        service.run_actions(vec![
            Action::Kick {
                conn: cid,
                reason: DisconnectReason::Error,
            },
            Action::CloseStream {
                conn: cid,
                stream_id: StreamId::new(1),
            },
        ]);

        assert!(matches!(
            rx.recv().await.unwrap(),
            ConnectionCommand::Kick { .. }
        ));
        assert!(matches!(
            rx.recv().await.unwrap(),
            ConnectionCommand::CloseStream { .. }
        ));
    }

    #[tokio::test]
    async fn handle_register_returns_resumed_false() {
        let mut service = make_service();
        let cid = conn_id();
        let (conn_tx, _conn_rx) = conn_channel::<S>();
        let state_handle = StateHandle::new(base_state());
        let (_writer, reader) = state_handle.split();

        let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
        service
            .handle(OrchestratorCommand::Register {
                conn_id: cid,
                state: reader,
                budget: StreamBudget::new(),
                resume_hash: None,
                conn_tx,
                control_stream_id: StreamId::new(0),
                resp: resp_tx,
            })
            .await
            .unwrap();

        let outcome = resp_rx.await.unwrap().unwrap();
        assert!(!outcome.resumed);
        assert!(service.state.connections.contains_key(&cid));
    }

    #[tokio::test]
    async fn handle_peer_disconnected_removes_connection() {
        let mut service = make_service();
        let cid = conn_id();
        let _rx = insert_conn(&mut service, cid, StreamId::new(0));
        assert!(service.state.connections.contains_key(&cid));

        service
            .handle(OrchestratorCommand::PeerDisconnected {
                conn: cid,
                reason: DisconnectReason::ClientClosed,
            })
            .await
            .unwrap();

        assert!(!service.state.connections.contains_key(&cid));
    }

    #[tokio::test]
    async fn handle_peer_connected_runs_actions_from_logic() {
        let mut service = make_service();
        let cid = conn_id();
        let mut rx = insert_conn(&mut service, cid, StreamId::new(0));

        service
            .handle(OrchestratorCommand::PeerConnected {
                conn: cid,
                auth: auth(),
                addr: "127.0.0.1:0".parse().unwrap(),
            })
            .await
            .unwrap();

        match rx.recv().await.unwrap() {
            ConnectionCommand::Dispatch { event, .. } => match event {
                StreamEvent::Outbound(OutboundMessage::Control(MockControlOut(42))) => {}
                _ => panic!("expected Control(MockControlOut(42))"),
            },
            _ => panic!("expected Dispatch"),
        }
    }

    #[tokio::test]
    async fn handle_shutdown_returns_true() {
        let mut service = make_service();
        assert!(service.handle(OrchestratorCommand::Shutdown).await.unwrap());
    }
}
