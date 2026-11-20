//! Shared test fixtures.
//!
//! Available via `pub mod testing` (behind the `testing` feature or
//! `cfg(test)`). Import from service crates with:
//!
//! ```ignore
//! use service_framework::testing::{MockRole, MockLogic, conn_id, auth, base_state};
//! ```
//!
//! `MockRole` is a `ServiceRole` whose `handshake` / `build_handler` are
//! never invoked by framework tests — they only need a concrete type that
//! satisfies the trait bounds. `MockLogic` returns a single distinguishable
//! `Action` from `on_peer_connected`, so tests can verify the full
//! `handle → on_* → run_actions → execute → ConnCmdTx` chain.

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lib_auth::token::keystore::KeyStore;
use lib_protocol::PermMask;
use lib_protocol::bytes::Bytes;
use lib_protocol::envelope::{EnvelopeKind, EnvelopePayload, ServiceKind, ServiceTypeTrait};
use lib_protocol::identifiers::{ConnectionId, IdUuid, StreamId, UserId};
use lib_transport::StreamTransport;
use lib_transport::stream::Kind;
use serde::{Deserializer, Serialize};

use crate::action::{Action, DispatchTarget};
use crate::command::DisconnectReason;
use crate::error::Result;
use crate::orchestrator::OrchestratorLogic;
use crate::role::{AuthContext, HandshakeOutcome, ServiceRole, StreamContext};
use crate::state::{BaseConnectionState, ConnectionPhase};

// ============================================================================
// Mock payload types
// ============================================================================
//
// `ServiceRole` requires `EnvelopePayload` on all four wire types. These
// mocks satisfy the bound without a real wire encoding — the framework's
// `receive_message` / `send_message` path is never exercised by framework
// unit tests, so `deserialize_body` is stubbed.

/// Inbound control-plane payload for `MockRole`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MockControlIn(pub u32);

pub const SERVICE: ServiceKind = ServiceKind(0);

pub struct MockService;
impl ServiceTypeTrait for MockService {
    const SERVICE: ServiceKind = SERVICE;
}

impl EnvelopePayload for MockControlIn {
    type Service = MockService;

    fn envelope_kind(&self) -> EnvelopeKind {
        EnvelopeKind::from_command(0)
    }

    fn deserialize_body<'de, D: Deserializer<'de>>(
        _kind: EnvelopeKind,
        _d: D,
    ) -> std::result::Result<Self, D::Error> {
        Err(<D::Error as serde::de::Error>::custom(
            "MockControlIn::deserialize_body is test-only",
        ))
    }
}

/// Outbound control-plane payload for `MockRole`. Only `.0` is used by
/// tests for equality assertions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MockControlOut(pub u32);

impl EnvelopePayload for MockControlOut {
    type Service = MockService;

    fn envelope_kind(&self) -> EnvelopeKind {
        EnvelopeKind::from_event(0)
    }

    fn deserialize_body<'de, D: Deserializer<'de>>(
        _kind: EnvelopeKind,
        _d: D,
    ) -> std::result::Result<Self, D::Error> {
        Err(<D::Error as serde::de::Error>::custom(
            "MockControlOut::deserialize_body is test-only",
        ))
    }
}

/// Inbound stream-plane payload for `MockRole`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MockStreamCommand(pub u32);

impl EnvelopePayload for MockStreamCommand {
    type Service = MockService;

    fn envelope_kind(&self) -> EnvelopeKind {
        EnvelopeKind::from_command(0)
    }

    fn deserialize_body<'de, D: Deserializer<'de>>(
        _kind: EnvelopeKind,
        _d: D,
    ) -> std::result::Result<Self, D::Error> {
        Err(<D::Error as serde::de::Error>::custom(
            "MockStreamCommand::deserialize_body is test-only",
        ))
    }
}

/// Outbound stream-plane payload for `MockRole`. Used by `execute_send_stream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MockStreamEvent(pub u32);

impl EnvelopePayload for MockStreamEvent {
    type Service = MockService;

    fn envelope_kind(&self) -> EnvelopeKind {
        EnvelopeKind::from_event(0)
    }

    fn deserialize_body<'de, D: Deserializer<'de>>(
        _kind: EnvelopeKind,
        _d: D,
    ) -> std::result::Result<Self, D::Error> {
        Err(<D::Error as serde::de::Error>::custom(
            "MockStreamEvent::deserialize_body is test-only",
        ))
    }
}

// ============================================================================
// MockRole
// ============================================================================

/// `ServiceRole` with the smallest possible associated types so that
/// `Action<S>` and `StreamEvent<S>` are easy to pattern-match in assertions.
#[derive(Clone)]
pub struct MockRole;

impl ServiceRole for MockRole {
    // Tiny channels and short timeout so tests can force `try_send → Full`
    // and `register` timeout without spinning up a real orchestrator.
    const CONN_CHANNEL_SIZE: usize = 4;
    const STREAM_CHANNEL_SIZE: usize = 4;

    const REGISTER_TIMEOUT: Duration = Duration::from_millis(50);
    const HANDSHAKE_TIMEOUT: Duration = Duration::from_millis(50);
    const RESUME_TTL: Duration = Duration::from_secs(0);

    type State = BaseConnectionState;
    type OrchestratorState = ();

    type ControlIn = MockControlIn;
    type ControlOut = MockControlOut;
    type StreamCommand = MockStreamCommand;
    type StreamEvent = MockStreamEvent;
    type InternalEvent = std::convert::Infallible;

    fn handshake<'a, T: StreamTransport>(
        _: Bytes,
        _: SocketAddr,
        _: &'a Arc<KeyStore>,
        _: &'a T,
    ) -> impl Future<Output = Result<HandshakeOutcome<Self>>> + Send + 'a {
        async { unimplemented!("MockRole::handshake not used in framework tests") }
    }
    fn new_orchestrator_state() {}
    fn build_handler<T: StreamTransport>(
        _: StreamContext<T, Self>,
    ) -> impl Future<Output = ()> + Send + 'static {
        async {}
    }
}

// ============================================================================
// Helpers
// ============================================================================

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

/// A minimal `BaseConnectionState` with a fresh `ConnectionId`, `UserId`,
/// empty `PermMask`, and `Active` phase.
pub fn base_state() -> BaseConnectionState {
    BaseConnectionState {
        id: conn_id(),
        user_id: UserId::new_v4(),
        addr: "127.0.0.1:0".parse().expect("static addr"),
        perm_mask: PermMask::default(),
        connected_at: Instant::now(),
        phase: ConnectionPhase::Active,
    }
}

// ============================================================================
// MockLogic
// ============================================================================

/// `OrchestratorLogic` whose `on_peer_connected` returns a single
/// `Action::SendControl { One(conn), MockControlOut(42) }` — the `42` lets
/// tests tell the dispatched event apart from any other payload.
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
            event: MockControlOut(42),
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
    fn on_control_command(_: &mut (), _: ConnectionId, _: MockControlIn) -> Vec<Action<MockRole>> {
        vec![]
    }
    fn on_stream_command(
        _: &mut (),
        _: ConnectionId,
        _: StreamId,
        _: MockStreamCommand,
    ) -> Vec<Action<MockRole>> {
        vec![]
    }
    fn on_internal(_: &mut (), event: std::convert::Infallible) -> Vec<Action<MockRole>> {
        match event {}
    }
}
