use lib_protocol::ResumeHash;
use lib_protocol::handler::Handler;
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::StateReader;
use rustc_hash::FxHashMap;
use std::time::Duration;
use std::time::Instant;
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

/// One resume entry.
#[derive(Debug, Clone)]
pub struct ResumeEntry {
    pub conn_id: ConnectionId,
    /// `None` while the connection is live; `Some(t)` when unregistered at `t`.
    pub disconnected_at: Option<Instant>,
}

pub struct ServiceState<S: ServiceRole> {
    pub connections: FxHashMap<ConnectionId, ConnectionHandle<S>>,
    pub resume: FxHashMap<ResumeHash, ResumeEntry>,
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
            self.resume.insert(
                h,
                ResumeEntry {
                    conn_id,
                    disconnected_at: None,
                },
            );
        }
        false // resumed=false until resume is implemented
    }

    fn unregister(&mut self, conn_id: ConnectionId) {
        self.connections.remove(&conn_id);
        let now = Instant::now();
        for entry in self.resume.values_mut() {
            if entry.conn_id == conn_id && entry.disconnected_at.is_none() {
                entry.disconnected_at = Some(now);
            }
        }
    }

    /// Drop resume entries whose connection has been disconnected for more
    /// than `ttl`. Live connections (`disconnected_at == None`) are kept while
    /// their `conn_id` is actually registered; a live entry whose connection
    /// has vanished (panic / aborted task) is marked disconnected now and gets
    /// the normal TTL. `ttl == Duration::ZERO` disables resume entirely.
    /// Returns how many entries were removed.
    pub fn reap_resume(&mut self, ttl: Duration) -> usize {
        let before = self.resume.len();
        let now = Instant::now();

        // Split borrows: `retain` mutates `resume` while reading `connections`.
        let Self {
            resume,
            connections,
            ..
        } = self;

        resume.retain(|_, e| {
            if e.disconnected_at.is_none() && !connections.contains_key(&e.conn_id) {
                // Connection died without unregister — mark it now so the
                // entry ages out like any other, instead of living forever.
                e.disconnected_at = Some(now);
                return true;
            }
            match e.disconnected_at {
                None => true, // live connection, present in `connections`
                Some(t) => !ttl.is_zero() && now.duration_since(t) < ttl,
            }
        });

        before - self.resume.len()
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
    fn run_actions(&mut self, actions: Vec<Action<S>>) {
        if actions.is_empty() {
            return;
        }
        debug!(n = actions.len(), "executing actions");
        for action in actions {
            self.execute(action);
        }
    }

    /// Best-effort dispatch: drop with `debug!` when full or unknown.
    /// For control-plane best-effort actions (SendControl, SendStream).
    fn dispatch_control(&self, conn: ConnectionId, cmd: ConnectionCommand<S>) {
        if let Some(h) = self.state.connections.get(&conn) {
            if h.tx.try_send(cmd).is_err() {
                debug!(conn = %conn, "execute: conn channel full, control dropped");
            }
        } else {
            debug!(conn = %conn, "execute: unknown connection");
        }
    }

    /// Critical dispatch: drop with `warn!` when full or unknown.
    /// For lifecycle actions (Kick, UpdateAuth, OpenStream, CloseStream).
    fn dispatch_critical(
        &self,
        conn: ConnectionId,
        cmd: ConnectionCommand<S>,
        action: &'static str,
    ) {
        if let Some(h) = self.state.connections.get(&conn) {
            if h.tx.try_send(cmd).is_err() {
                warn!(
                    conn = %conn,
                    action,
                    "execute: conn channel full, critical action dropped",
                );
            }
        } else {
            warn!(
                conn = %conn,
                action,
                "execute: unknown connection, critical action dropped",
            );
        }
    }

    fn send_control(&self, conn: ConnectionId, event: &S::ControlOut) {
        if let Some(h) = self.state.connections.get(&conn) {
            let cmd = ConnectionCommand::Dispatch {
                stream_id: h.control_stream_id,
                event: StreamEvent::Outbound(OutboundMessage::Control(event.clone())),
            };
            if h.tx.try_send(cmd).is_err() {
                debug!(conn = %conn, "send control: channel full, dropped");
            }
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
                    // Snapshot ids to avoid holding a borrow while sending.
                    let ids: Vec<ConnectionId> = self.state.connections.keys().copied().collect();
                    for conn in ids {
                        self.send_control(conn, &event);
                    }
                }
            },
            Action::SendStream {
                conn,
                stream_id,
                event,
            } => {
                self.dispatch_control(
                    conn,
                    ConnectionCommand::Dispatch {
                        stream_id,
                        event: StreamEvent::Outbound(OutboundMessage::Stream(event)),
                    },
                );
            }
            Action::OpenStream {
                conn,
                kind,
                stream_id,
            } => {
                self.dispatch_critical(
                    conn,
                    ConnectionCommand::OpenStream { kind, stream_id },
                    "OpenStream",
                );
            }
            Action::CloseStream { conn, stream_id } => {
                self.dispatch_critical(
                    conn,
                    ConnectionCommand::CloseStream { stream_id },
                    "CloseStream",
                );
            }
            Action::Kick { conn, reason } => {
                self.dispatch_critical(conn, ConnectionCommand::Kick { reason }, "Kick");
            }
            Action::UpdateAuth { conn, perm_mask } => {
                self.dispatch_critical(
                    conn,
                    ConnectionCommand::UpdateAuth { perm_mask },
                    "UpdateAuth",
                );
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
                self.state.reap_resume(S::RESUME_TTL);
                let actions = L::on_peer_disconnected(&mut self.orch_state, conn, reason);
                self.run_actions(actions);
                Ok(false)
            }
            OrchestratorCommand::StreamOpened {
                conn,
                stream_id,
                kind,
            } => {
                let actions = L::on_stream_opened(&mut self.orch_state, conn, stream_id, kind);
                self.run_actions(actions);
                Ok(false)
            }
            OrchestratorCommand::StreamClosed { conn, stream_id } => {
                let actions = L::on_stream_closed(&mut self.orch_state, conn, stream_id);
                self.run_actions(actions);
                Ok(false)
            }
            OrchestratorCommand::Inbound { conn, msg } => {
                let actions = match msg {
                    InboundMessage::Control(cmd) => {
                        L::on_control_command(&mut self.orch_state, conn, cmd)
                    }
                    InboundMessage::Stream { stream_id, cmd } => {
                        L::on_stream_command(&mut self.orch_state, conn, stream_id, cmd)
                    }
                };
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
    use lib_protocol::state::StateHandle;
    use lib_protocol::{PermMask, ResumeSecret};
    use lib_transport::stream::Kind;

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
        st.id = cid;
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
    async fn execute_kick_unknown_conn_is_noop() {
        let mut service = make_service();
        // Just verify no panic and no side effect.
        service.execute(Action::Kick {
            conn: conn_id(),
            reason: DisconnectReason::Kicked,
        });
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
    async fn handle_register_inserts_connection() {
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
        assert_eq!(service.state.resume.len(), 0); // no resume_hash
    }

    #[tokio::test]
    async fn handle_register_inserts_resume_entry() {
        let mut service = make_service();
        let cid = conn_id();
        let secret = ResumeSecret::generate().unwrap();
        let hash = secret.hash();

        let (conn_tx, _conn_rx) = conn_channel::<S>();
        let state_handle = StateHandle::new(base_state());
        let (_writer, reader) = state_handle.split();

        let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
        service
            .handle(OrchestratorCommand::Register {
                conn_id: cid,
                state: reader,
                budget: StreamBudget::new(),
                resume_hash: Some(hash),
                conn_tx,
                control_stream_id: StreamId::new(0),
                resp: resp_tx,
            })
            .await
            .unwrap();
        let _ = resp_rx.await.unwrap().unwrap();

        assert_eq!(service.state.resume.len(), 1);
        let entry = service.state.resume.values().next().unwrap();
        assert_eq!(entry.conn_id, cid);
        assert!(entry.disconnected_at.is_none());
    }

    #[tokio::test]
    async fn register_rejects_duplicate_conn() {
        let mut service = make_service();
        let cid = conn_id();

        for _ in 0..2 {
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
            let _ = resp_rx.await.unwrap().unwrap();
        }

        assert_eq!(service.state.connections.len(), 1);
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
    async fn unregister_marks_resume_disconnected() {
        let mut service = make_service();
        let cid = conn_id();
        let secret = ResumeSecret::generate().unwrap();
        let hash = secret.hash();

        // Insert a connection with a resume hash manually.
        let (conn_tx, _conn_rx) = conn_channel::<S>();
        let state_handle = StateHandle::new(base_state());
        let (_writer, reader) = state_handle.split();
        let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
        service
            .handle(OrchestratorCommand::Register {
                conn_id: cid,
                state: reader,
                budget: StreamBudget::new(),
                resume_hash: Some(hash),
                conn_tx,
                control_stream_id: StreamId::new(0),
                resp: resp_tx,
            })
            .await
            .unwrap();
        let _ = resp_rx.await.unwrap().unwrap();

        // Disconnect.
        service
            .handle(OrchestratorCommand::PeerDisconnected {
                conn: cid,
                reason: DisconnectReason::ClientClosed,
            })
            .await
            .unwrap();

        // With RESUME_TTL = 0, reap_resume drops the entry entirely.
        // The important invariant: no stale entry for the conn.
        for e in service.state.resume.values() {
            assert_ne!(e.conn_id, cid, "stale resume entry for {cid}");
        }
    }

    #[tokio::test]
    async fn reap_resume_drops_expired() {
        let mut service = make_service();
        let cid = conn_id();
        let secret = ResumeSecret::generate().unwrap();
        let hash = secret.hash();

        // Insert a resume entry that is already disconnected.
        service.state.resume.insert(
            hash,
            ResumeEntry {
                conn_id: cid,
                disconnected_at: Some(
                    std::time::Instant::now() - std::time::Duration::from_secs(10),
                ),
            },
        );

        let n = service.state.reap_resume(std::time::Duration::from_secs(1));
        assert_eq!(n, 1);
        assert!(service.state.resume.is_empty());
    }

    #[tokio::test]
    async fn reap_resume_keeps_live() {
        let mut service = make_service();
        let cid = conn_id();
        let secret = ResumeSecret::generate().unwrap();
        let hash = secret.hash();

        service.state.resume.insert(
            hash,
            ResumeEntry {
                conn_id: cid,
                disconnected_at: None,
            },
        );

        let n = service
            .state
            .reap_resume(std::time::Duration::from_secs(60));
        assert_eq!(n, 0);
        assert_eq!(service.state.resume.len(), 1);
    }

    #[tokio::test]
    async fn reap_resume_zero_ttl_drops_disconnected() {
        let mut service = make_service();
        let secret = ResumeSecret::generate().unwrap();
        let hash = secret.hash();

        service.state.resume.insert(
            hash,
            ResumeEntry {
                conn_id: conn_id(),
                disconnected_at: Some(std::time::Instant::now()),
            },
        );
        let n = service.state.reap_resume(std::time::Duration::ZERO);
        assert_eq!(n, 1);
        assert!(service.state.resume.is_empty());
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
