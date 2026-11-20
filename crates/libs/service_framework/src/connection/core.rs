//! Stateful half of `Connection`.
//!
//! Everything the supervisor touches **except** the QUIC session itself.
//! Keeping `Session` out means `ConnectionCore::handle` is testable without
//! spinning up a real QUIC handshake.
//!
//! # Invariants
//!
//! - `ConnectionCore::handle` НЕ обрабатывает `OpenStream` (нужен `Session`).
//!   `Connection::handle` перехватывает его. `unreachable!` в `core::handle` —
//!   страховка от рефакторингов: новый `ConnectionCommand` должен либо
//!   попасть сюда (и получить тест), либо быть перехвачен в `Connection`.
//! - `slots` — единственный источник истины для живых стримов.
//!   `StreamGroup` — только топология (master/children), не список.
//! - `tasks: JoinSet<(StreamId, Kind)>` — контракт: каждый handler возвращает
//!   `(StreamId, Kind)`, чтобы `StreamFinished` знал, что закрылось.
//!
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::StateWriter;
use lib_transport::stream::StreamGroup;
use lib_transport::stream::opened::OpenedStreams;
use lib_transport::stream::{Kind, TopologyEffect};
use tokio::task::JoinSet;
use tracing::{debug, error, info};

use crate::channel::ConnCmdRx;
use crate::client::OrchestratorClient;
use crate::command::{ConnectionCommand, StreamFinished};
use crate::error::{Error, Result};
use crate::event::StreamEvent;
use crate::role::{ServiceRole, StreamBudget};

use super::slots::Slots;

/// Everything about a connection that is not the QUIC session.
pub struct ConnectionCore<S: ServiceRole> {
    pub(crate) id: ConnectionId,
    pub(crate) orchestrator: OrchestratorClient<S>,
    pub(crate) cmd_rx: ConnCmdRx<S>,
    pub(crate) tasks: JoinSet<(StreamId, Kind)>,
    pub(crate) slots: Slots<S>,
    pub(crate) group: StreamGroup,
    pub(crate) budget: StreamBudget,
    pub(crate) state: StateWriter<S::State>,
    pub(crate) opened_streams: OpenedStreams,
}

impl<S: ServiceRole> ConnectionCore<S> {
    pub(crate) fn new(
        id: ConnectionId,
        orchestrator: OrchestratorClient<S>,
        cmd_rx: ConnCmdRx<S>,
        budget: StreamBudget,
        state: StateWriter<S::State>,
        opened_streams: OpenedStreams,
    ) -> Self {
        Self {
            id,
            orchestrator,
            cmd_rx,
            tasks: JoinSet::new(),
            slots: Slots::new(),
            group: StreamGroup::new(),
            budget,
            state,
            opened_streams,
        }
    }
}

impl<S: ServiceRole> lib_protocol::handler::Handler for ConnectionCore<S> {
    type Error = Error;
    type Message = ConnectionCommand<S>;

    /// Handle every `ConnectionCommand` except `OpenStream`.
    ///
    /// `OpenStream` is the only command that needs the QUIC session, so it
    /// lives on `Connection::handle`. Everything else — dispatch, close, kick,
    /// auth update, stream-finished topology, worker panic, shutdown — is
    /// pure state manipulation and is tested here.
    ///
    /// No `#[instrument]` — callers (`Connection::handle`) already wrap this
    /// in a `handle{conn=..., msg=...}` span; adding another would just
    /// duplicate the fields in the log.
    async fn handle(&mut self, msg: ConnectionCommand<S>) -> Result<bool> {
        match msg {
            ConnectionCommand::StreamFinished(StreamFinished { stream_id, kind }) => {
                self.slots.remove(stream_id);
                self.orchestrator.stream_closed(self.id, stream_id);
                match self.group.remove(stream_id) {
                    TopologyEffect::MasterClosed { children } => {
                        info!(conn = %self.id, %stream_id, n_children = children.len(), "master closed");
                        for child in children {
                            if let Some(slot) = self.slots.remove(child) {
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
                            if let Some(slot) = self.slots.get(master_id) {
                                let _ = slot.tx.try_send(StreamEvent::ChildClosed {
                                    stream_id: info.id,
                                    kind: info.kind,
                                });
                            }
                        }
                        Ok(false)
                    }
                    TopologyEffect::Unknown => {
                        debug!(conn = %self.id, %stream_id, %kind, "unknown stream");
                        Ok(false)
                    }
                }
            }
            ConnectionCommand::WorkerPanic(e) => {
                error!(conn = %self.id, "panic: {e}");
                Ok(true)
            }
            ConnectionCommand::Dispatch { stream_id, event } => {
                if let Some(slot) = self.slots.get(stream_id) {
                    let _ = slot.tx.try_send(event);
                } else {
                    debug!(conn = %self.id, %stream_id, "dispatch to unknown");
                }
                Ok(false)
            }
            ConnectionCommand::OpenStream { .. } => {
                // `Connection::handle` intercepts this before delegating.
                unreachable!("ConnectionCore::handle received OpenStream")
            }
            ConnectionCommand::CloseStream { stream_id } => {
                if let Some(slot) = self.slots.remove(stream_id) {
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
        unreachable!(
            "ConnectionCore::receive is not part of the runtime path; \
             use Connection::receive which has the QUIC session"
        )
    }
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::{conn_channel, orchestrator_channel, stream_channel};
    use crate::command::OrchestratorCommand;
    use crate::event::StreamEvent;
    use crate::testing::{MockRole, base_state, conn_id};
    use lib_protocol::PermMask;
    use lib_protocol::handler::Handler;
    use lib_protocol::state::StateHandle;
    use lib_transport::stream::StreamGroup;

    type S = MockRole;

    struct Fixture {
        core: ConnectionCore<S>,
        orch_rx: crate::channel::OrchCmdRx<S>,
        stream_rx: crate::channel::StreamEventRx<S>,
        stream_id: StreamId,
        kind: Kind,
    }

    /// Build a `ConnectionCore` with one stream already registered
    /// (`stream_id`, `kind`) and its event receiver returned to the caller.
    fn make_with_stream(kind: Kind) -> Fixture {
        let cid = conn_id();
        let (orch_tx, orch_rx) = orchestrator_channel::<S>(8);
        let orchestrator = OrchestratorClient::new(orch_tx);

        let (cmd_tx, cmd_rx) = conn_channel::<S>();
        // Drop the sender — receive() isn't called in these tests.
        let _ = cmd_tx;

        let state_handle = StateHandle::new(base_state());
        let (state_writer, _state_reader) = state_handle.split();

        let mut core = ConnectionCore::<S>::new(
            cid,
            orchestrator,
            cmd_rx,
            StreamBudget::new(),
            state_writer,
            OpenedStreams::new(),
        );

        let stream_id = StreamId::new(42);
        let (stream_tx, stream_rx) = stream_channel::<S>();
        core.slots.insert(stream_id, kind, stream_tx);

        Fixture {
            core,
            orch_rx,
            stream_rx,
            stream_id,
            kind,
        }
    }

    fn make_empty() -> (ConnectionCore<S>, crate::channel::OrchCmdRx<S>) {
        let cid = conn_id();
        let (orch_tx, orch_rx) = orchestrator_channel::<S>(8);
        let orchestrator = OrchestratorClient::new(orch_tx);

        let (cmd_tx, cmd_rx) = conn_channel::<S>();
        let _ = cmd_tx;

        let state_handle = StateHandle::new(base_state());
        let (state_writer, _state_reader) = state_handle.split();

        let core = ConnectionCore::<S>::new(
            cid,
            orchestrator,
            cmd_rx,
            StreamBudget::new(),
            state_writer,
            OpenedStreams::new(),
        );
        (core, orch_rx)
    }

    #[tokio::test]
    async fn dispatch_to_known_stream_forwards_event() {
        let mut f = make_with_stream(Kind::new(5));
        let cmd = ConnectionCommand::Dispatch {
            stream_id: f.stream_id,
            event: StreamEvent::Close,
        };
        let cont = f.core.handle(cmd).await.unwrap();
        assert!(!cont);

        match f.stream_rx.recv().await.unwrap() {
            StreamEvent::Close => {}
            _ => panic!("expected StreamEvent::Close"),
        }
    }

    #[tokio::test]
    async fn dispatch_to_unknown_stream_is_noop() {
        let (mut core, _orch_rx) = make_empty();
        let cmd = ConnectionCommand::Dispatch {
            stream_id: StreamId::new(999),
            event: StreamEvent::Close,
        };
        let cont = core.handle(cmd).await.unwrap();
        assert!(!cont);
    }

    #[tokio::test]
    async fn close_stream_removes_and_signals() {
        let mut f = make_with_stream(Kind::new(5));
        let cmd = ConnectionCommand::CloseStream {
            stream_id: f.stream_id,
        };
        let cont = f.core.handle(cmd).await.unwrap();
        assert!(!cont);

        match f.stream_rx.recv().await.unwrap() {
            StreamEvent::Close => {}
            _ => panic!("expected StreamEvent::Close"),
        }
        assert!(f.core.slots.get(f.stream_id).is_none());
    }

    #[tokio::test]
    async fn kick_returns_true() {
        let (mut core, _orch_rx) = make_empty();
        let cmd = ConnectionCommand::Kick {
            reason: crate::command::DisconnectReason::Kicked,
        };
        assert!(core.handle(cmd).await.unwrap());
    }

    #[tokio::test]
    async fn shutdown_returns_true() {
        let (mut core, _orch_rx) = make_empty();
        assert!(core.handle(ConnectionCommand::Shutdown).await.unwrap());
    }

    #[tokio::test]
    async fn worker_panic_returns_true() {
        let (mut core, _orch_rx) = make_empty();
        // Build a JoinError by spawning a task that panics and awaiting it.
        let handle = tokio::spawn(async { panic!("boom") });
        let join_err = handle.await.unwrap_err();

        let cont = core
            .handle(ConnectionCommand::WorkerPanic(join_err))
            .await
            .unwrap();
        assert!(cont);
    }

    #[tokio::test]
    async fn update_auth_modifies_state() {
        // `BaseConnectionState::perm_mask` is written via the default
        // `ServiceRole::update_perm_mask`; no panic = the wiring holds.
        let (mut core, _orch_rx) = make_empty();
        let cmd = ConnectionCommand::UpdateAuth {
            perm_mask: PermMask::default(),
        };
        assert!(!core.handle(cmd).await.unwrap());
    }

    #[tokio::test]
    async fn stream_finished_child_closed_signals_master() {
        // Master = StreamId(1), child = StreamId(2). Remove the child;
        // the master's event receiver should see ChildClosed { id: 2, kind }.
        let cid = conn_id();
        let (orch_tx, mut orch_rx) = orchestrator_channel::<S>(8);
        let orchestrator = OrchestratorClient::new(orch_tx);
        let (cmd_tx, cmd_rx) = conn_channel::<S>();
        let _ = cmd_tx;
        let state_handle = StateHandle::new(base_state());
        let (state_writer, _state_reader) = state_handle.split();

        let mut core = ConnectionCore::<S>::new(
            cid,
            orchestrator,
            cmd_rx,
            StreamBudget::new(),
            state_writer,
            OpenedStreams::new(),
        );

        let master_id = StreamId::new(1);
        let child_id = StreamId::new(2);
        let master_kind = Kind::new(0);
        let child_kind = Kind::new(5);

        let (master_tx, mut master_rx) = stream_channel::<S>();
        let (child_tx, _child_rx) = stream_channel::<S>();
        core.slots.insert(master_id, master_kind, master_tx);
        core.slots.insert(child_id, child_kind, child_tx);
        core.group = StreamGroup::new();
        core.group.set_master(master_id, master_kind).unwrap();
        core.group.add_child(child_id, child_kind);

        let cmd = ConnectionCommand::StreamFinished(StreamFinished {
            stream_id: child_id,
            kind: child_kind,
        });
        let cont = core.handle(cmd).await.unwrap();
        assert!(!cont);

        // Master received ChildClosed.
        match master_rx.recv().await.unwrap() {
            StreamEvent::ChildClosed { stream_id, kind } => {
                assert_eq!(stream_id, child_id);
                assert_eq!(kind, child_kind);
            }
            other => panic!("expected ChildClosed, got something else"),
        }

        // Orchestrator received StreamClosed for the child.
        match orch_rx.recv().await.unwrap() {
            OrchestratorCommand::StreamClosed { conn, stream_id } => {
                assert_eq!(conn, cid);
                assert_eq!(stream_id, child_id);
            }
            _ => panic!("expected StreamClosed"),
        }

        // Child removed from slots.
        assert!(core.slots.get(child_id).is_none());
        assert!(core.slots.get(master_id).is_some());
    }

    #[tokio::test]
    async fn stream_finished_master_closed_shuts_down() {
        let cid = conn_id();
        let (orch_tx, mut orch_rx) = orchestrator_channel::<S>(8);
        let orchestrator = OrchestratorClient::new(orch_tx);
        let (cmd_tx, cmd_rx) = conn_channel::<S>();
        let _ = cmd_tx;
        let state_handle = StateHandle::new(base_state());
        let (state_writer, _state_reader) = state_handle.split();

        let mut core = ConnectionCore::<S>::new(
            cid,
            orchestrator,
            cmd_rx,
            StreamBudget::new(),
            state_writer,
            OpenedStreams::new(),
        );

        let master_id = StreamId::new(1);
        let child_id = StreamId::new(2);
        let master_kind = Kind::new(0);
        let child_kind = Kind::new(5);

        let (master_tx, _master_rx) = stream_channel::<S>();
        let (child_tx, mut child_rx) = stream_channel::<S>();
        core.slots.insert(master_id, master_kind, master_tx);
        core.slots.insert(child_id, child_kind, child_tx);
        core.group = StreamGroup::new();
        core.group.set_master(master_id, master_kind).unwrap();
        core.group.add_child(child_id, child_kind);

        let cmd = ConnectionCommand::StreamFinished(StreamFinished {
            stream_id: master_id,
            kind: master_kind,
        });
        let cont = core.handle(cmd).await.unwrap();
        assert!(cont, "master close should terminate the connection");

        // Child received Close.
        match child_rx.recv().await.unwrap() {
            StreamEvent::Close => {}
            _ => panic!("expected StreamEvent::Close to child"),
        }

        // Orchestrator got StreamClosed for both.
        let mut closed = Vec::new();
        for _ in 0..2 {
            match orch_rx.recv().await.unwrap() {
                OrchestratorCommand::StreamClosed { stream_id, .. } => closed.push(stream_id),
                _ => panic!("expected StreamClosed"),
            }
        }
        assert!(closed.contains(&master_id));
        assert!(closed.contains(&child_id));

        // All slots removed.
        assert!(core.slots.get(master_id).is_none());
        assert!(core.slots.get(child_id).is_none());
    }

    #[tokio::test]
    async fn stream_finished_unknown_is_noop() {
        let (mut core, _orch_rx) = make_empty();
        let cmd = ConnectionCommand::StreamFinished(StreamFinished {
            stream_id: StreamId::new(777),
            kind: Kind::new(5),
        });
        let cont = core.handle(cmd).await.unwrap();
        assert!(!cont);
    }

    #[tokio::test]
    #[should_panic(expected = "ConnectionCore::handle received OpenStream")]
    async fn open_stream_must_be_handled_by_connection() {
        let (mut core, _orch_rx) = make_empty();
        let cmd = ConnectionCommand::OpenStream {
            kind: Kind::new(5),
            stream_id: StreamId::new(1),
        };
        let _ = core.handle(cmd).await;
    }
}
