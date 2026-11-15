//! Shared test fixtures.
//!
//! `MockRole` is a `ServiceRole` whose codec/handshake methods are never
//! invoked by the framework tests — they only need a concrete type that
//! satisfies the trait bounds. `MockLogic` returns a single distinguishable
//! `Action` from `on_peer_connected` so tests can verify the full
//! `handle → on_* → run_actions → execute → ConnCmdTx` chain.

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use lib_auth::token::keystore::KeyStore;
use lib_protocol::PermMask;
use lib_protocol::bytes::Bytes;
use lib_protocol::identifiers::{ConnectionId, IdUuid, StreamId, UserId};
use lib_quic::stream::Kind;
use lib_quic::{RecvStream, SendStream, Session};

use crate::action::{Action, DispatchTarget};
use crate::command::DisconnectReason;
use crate::error::Result;
use crate::orchestrator::OrchestratorLogic;
use crate::role::{AuthContext, HandshakeOutcome, ServiceRole, StreamContext};

/// `ServiceRole` with the smallest possible associated types so that
/// `Action<S>` and `StreamEvent<S>` are easy to pattern-match in assertions.
#[derive(Clone)]
pub struct MockRole;

impl ServiceRole for MockRole {
    // Tiny channels and short timeout so tests can force `try_send → Full`
    // and `register` timeout without spinning up a real orchestrator.
    // `conn_channel()` uses CONN_CHANNEL_SIZE; `stream_channel()` uses
    // STREAM_CHANNEL_SIZE.
    const CONN_CHANNEL_SIZE: usize = 4;
    const STREAM_CHANNEL_SIZE: usize = 4;
    const REGISTER_TIMEOUT: Duration = Duration::from_millis(50);

    type State = ();
    type OrchestratorState = ();

    type ControlIn = ();
    type ControlOut = u32;
    type StreamCommand = ();
    type StreamEvent = ();
    type InternalEvent = std::convert::Infallible;

    fn parse_control_in(_: Bytes) -> Result<()> {
        Ok(())
    }
    fn encode_control_out(_: &u32) -> Result<Bytes> {
        Ok(Bytes::new())
    }
    fn parse_stream_command(_: Kind, _: Bytes) -> Result<()> {
        Ok(())
    }
    fn encode_stream_event(_: Kind, _: &()) -> Result<Bytes> {
        Ok(Bytes::new())
    }
    fn handshake<'a>(
        _: Bytes,
        _: SocketAddr,
        _: &'a Arc<KeyStore>,
        _: &'a Session,
    ) -> impl Future<Output = Result<HandshakeOutcome<Self>>> + Send + 'a {
        async { unimplemented!("MockRole::handshake not used in framework tests") }
    }
    fn new_orchestrator_state() {}
    fn open_bi_stream(
        _: &Session,
        _: Kind,
        _: StreamId,
    ) -> impl Future<Output = Result<(SendStream, RecvStream)>> + Send + '_ {
        async { unimplemented!("MockRole::open_bi_stream not used in framework tests") }
    }
    fn build_handler(_: StreamContext<Self>) -> impl Future<Output = ()> + Send + 'static {
        async {}
    }
    fn update_perm_mask(_: &mut (), _: PermMask) {}
}

/// Any fresh `ConnectionId`.
pub fn conn_id() -> ConnectionId {
    ConnectionId::new(UserId::new_v4())
}

/// `AuthContext` with a fresh user and no permissions.
pub fn auth() -> AuthContext {
    AuthContext {
        user_id: UserId::new_v4(),
        perm_mask: PermMask::default(),
    }
}

/// `OrchestratorLogic` whose `on_peer_connected` returns a single
/// `Action::SendControl { One(conn), 42 }` — the `42` lets tests tell
/// the dispatched event apart from any other `u32`.
pub struct MockLogic;

impl OrchestratorLogic<MockRole> for MockLogic {
    fn on_peer_connected(
        _: &mut (),
        conn: ConnectionId,
        _: AuthContext,
        _: SocketAddr,
    ) -> Vec<Action<MockRole>> {
        vec![Action::SendControl {
            target: DispatchTarget::One(conn),
            event: 42,
        }]
    }
    fn on_peer_disconnected(
        _: &mut (),
        _: ConnectionId,
        _: DisconnectReason,
    ) -> Vec<Action<MockRole>> {
        vec![]
    }
    fn on_stream_opened(
        _: &mut (),
        _: ConnectionId,
        _: StreamId,
        _: Kind,
    ) -> Vec<Action<MockRole>> {
        vec![]
    }
    fn on_stream_closed(_: &mut (), _: ConnectionId, _: StreamId) -> Vec<Action<MockRole>> {
        vec![]
    }
    fn on_control_command(_: &mut (), _: ConnectionId, _: ()) -> Vec<Action<MockRole>> {
        vec![]
    }
    fn on_stream_command(_: &mut (), _: ConnectionId, _: StreamId, _: ()) -> Vec<Action<MockRole>> {
        vec![]
    }
    fn on_internal(_: &mut (), event: std::convert::Infallible) -> Vec<Action<MockRole>> {
        match event {}
    }
}
