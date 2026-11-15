//! What differs between services: wire codec, handshake, stream open.
//!
//! The framework provides lifecycle, channels, control stream, and
//! supervision — everything here is what a new service must provide to
//! plug into it.

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use lib_auth::token::keystore::KeyStore;
use lib_protocol::PermMask;
use lib_protocol::ResumeHash;
use lib_protocol::identifiers::{ConnectionId, StreamId, UserId};
use lib_protocol::state::StateReader;
use lib_quic::stream::Kind;
use lib_quic::stream::opened::OpenedStreams;
use lib_quic::{RecvStream, SendStream, Session};
use rustc_hash::FxHashMap;

use crate::channel::StreamEventRx;
use crate::client::OrchestratorClient;
use crate::error::Result;

pub type Bytes = lib_protocol::bytes::Bytes;

/// Identity of a connected peer, produced by `ServiceRole::handshake`.
#[derive(Debug, Clone)]
pub struct AuthContext {
    pub user_id: UserId,
    pub perm_mask: PermMask,
}

/// Per-connection stream limits, keyed by `Kind`.
///
/// The framework never opens more than `limit_for(kind)` streams of a
/// given kind on one connection (`Connection::open_one` enforces this).
/// `set(kind, 0)` means "no streams of this kind", not "unlimited".
#[derive(Debug, Clone, Default)]
pub struct StreamBudget {
    per_kind: FxHashMap<Kind, u8>,
}

impl StreamBudget {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set(&mut self, kind: Kind, limit: u8) {
        self.per_kind.insert(kind, limit);
    }
    pub fn limit_for(&self, kind: Kind) -> u8 {
        self.per_kind.get(&kind).copied().unwrap_or(0)
    }
}

/// What `ServiceRole::handshake` returns once it has decided the outcome.
///
/// The framework takes it from here: registers `conn_id` + `state` in
/// `ServiceState`, sends `response` on the control stream, opens every
/// `opened_streams` entry through `open_bi_stream`, and spawns a
/// `Connection` that enforces `budget`.
pub struct HandshakeOutcome<S: ServiceRole> {
    pub conn_id: ConnectionId,
    pub auth: AuthContext,
    pub state: S::State,
    pub opened_streams: OpenedStreams,
    pub response: S::ControlOut,
    pub budget: StreamBudget,
    pub resume_hash: Option<ResumeHash>,
}

/// Everything a stream handler needs: its id/kind, the shared state, the
/// orchestrator client, the event channel from `Connection`, and the raw
/// QUIC halves to drive the wire.
pub struct StreamContext<S: ServiceRole> {
    pub conn: ConnectionId,
    pub stream_id: StreamId,
    pub kind: Kind,
    pub state: StateReader<S::State>,
    pub orchestrator: OrchestratorClient<S>,
    pub events: StreamEventRx<S>,
    pub send: SendStream,
    pub recv: RecvStream,
}

/// What differs between services.
///
/// The methods split into three groups:
///
/// - **Codec** — `parse_control_in`, `encode_control_out`,
///   `parse_stream_command`, `encode_stream_event`. Wire format for the
///   control plane and per-kind stream plane.
///
/// - **Lifecycle** — `handshake` (decide who the peer is and what to
///   open), `open_bi_stream` (open a server-initiated stream of a given
///   kind), `build_handler` (drive a stream to completion). Each is
///   called exactly once per connection / stream.
///
/// - **State** — `new_orchestrator_state`, `update_perm_mask`. Wire the
///   service's own state into the framework's lifecycle.
pub trait ServiceRole: Send + Sync + Sized + 'static {
    // ===== Tuning (override only with a measured reason) =====

    /// Capacity of the per-connection command channel (`ConnCmdTx` → `ConnCmdRx`).
    ///
    /// This is burst tolerance for `Action`s from the orchestrator. If you
    /// see `try_send` dropping under normal load, that means `execute` is
    /// not draining fast enough — increasing this masks the problem. Increase
    /// only if you've measured a genuine burst pattern (e.g. broadcast to
    /// N subscribers in one `on_peer_connected` callback).
    const CONN_CHANNEL_SIZE: usize = 1024;

    /// Capacity of the per-stream event channel (`StreamEventTx` → `StreamEventRx`).
    ///
    /// Filled by `Connection::handle(Dispatch)`, drained by the stream handler.
    /// `try_send → Full` here means the handler is slower than the dispatcher —
    /// that's a handler bug, not a sizing problem. Increase only if a single
    /// `Action::SendStream` can legitimately emit a burst (e.g. replay N chat
    /// messages at once after reconnect).
    const STREAM_CHANNEL_SIZE: usize = 64;

    /// How long `OrchestratorClient::register` waits for `ServiceState::register`.
    ///
    /// `register` is an in-memory `FxHashMap::insert`. A timeout means the
    /// orchestrator task is stuck. Decrease for fail-fast, increase only if
    /// the orchestrator has a measured cold-start cost on first connection.
    const REGISTER_TIMEOUT: Duration = Duration::from_secs(5);

    type State: Clone + Send + Sync + 'static;
    type OrchestratorState: Send + 'static;

    type ControlIn: Send + Unpin + 'static;
    type ControlOut: Clone + Send + Unpin + 'static;
    type StreamCommand: Send + Unpin + 'static;
    type StreamEvent: Clone + Send + Unpin + 'static;
    type InternalEvent: Send + Unpin + 'static;

    fn parse_control_in(bytes: Bytes) -> Result<Self::ControlIn>;
    fn encode_control_out(msg: &Self::ControlOut) -> Result<Bytes>;

    fn parse_stream_command(kind: Kind, bytes: Bytes) -> Result<Self::StreamCommand>;
    fn encode_stream_event(kind: Kind, event: &Self::StreamEvent) -> Result<Bytes>;

    fn handshake<'a>(
        client_hello: Bytes,
        addr: SocketAddr,
        ks: &'a Arc<KeyStore>,
        session: &'a Session,
    ) -> impl Future<Output = Result<HandshakeOutcome<Self>>> + Send + 'a;

    fn new_orchestrator_state() -> Self::OrchestratorState;

    fn open_bi_stream(
        session: &Session,
        kind: Kind,
        stream_id: StreamId,
    ) -> impl Future<Output = Result<(SendStream, RecvStream)>> + Send + '_;

    fn build_handler(ctx: StreamContext<Self>) -> impl Future<Output = ()> + Send + 'static;

    /// Apply a new perm_mask on the connection state. Framework calls this
    /// when the orchestrator issues `Action::UpdateAuth`.
    fn update_perm_mask(state: &mut Self::State, perm_mask: PermMask);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_and_get_roundtrip() {
        let mut b = StreamBudget::new();
        b.set(Kind::new(0), 1);
        b.set(Kind::new(5), 2);
        assert_eq!(b.limit_for(Kind::new(0)), 1);
        assert_eq!(b.limit_for(Kind::new(5)), 2);
    }

    #[test]
    fn unknown_kind_is_zero() {
        let b = StreamBudget::new();
        assert_eq!(b.limit_for(Kind::new(999)), 0);
    }

    #[test]
    fn set_overwrites() {
        let mut b = StreamBudget::new();
        b.set(Kind::new(5), 1);
        b.set(Kind::new(5), 3);
        assert_eq!(b.limit_for(Kind::new(5)), 3);
    }

    #[test]
    fn new_equals_default() {
        let a = StreamBudget::new();
        let b = StreamBudget::default();
        for k in [Kind::new(0), Kind::new(5), Kind::new(999)] {
            assert_eq!(a.limit_for(k), b.limit_for(k));
        }
    }

    #[test]
    fn zero_limit_is_zero() {
        // Documents the current semantics: `set(kind, 0)` means "no streams
        // of this kind allowed", not "unlimited". If we ever want "unlimited",
        // StreamBudget needs an Option<u8> or a sentinel.
        let mut b = StreamBudget::new();
        b.set(Kind::new(5), 0);
        assert_eq!(b.limit_for(Kind::new(5)), 0);
    }

    #[test]
    fn distinct_kinds_are_independent() {
        let mut b = StreamBudget::new();
        b.set(Kind::new(0), 1);
        b.set(Kind::new(5), 2);
        b.set(Kind::new(7), 3);
        assert_eq!(b.limit_for(Kind::new(0)), 1);
        assert_eq!(b.limit_for(Kind::new(5)), 2);
        assert_eq!(b.limit_for(Kind::new(7)), 3);
        assert_eq!(b.limit_for(Kind::new(8)), 0);
    }
}
