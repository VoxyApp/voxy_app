//! What differs between services: wire types, handshake, stream build.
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
use lib_protocol::bytes::Bytes;
use lib_protocol::envelope::EnvelopePayload;
use lib_protocol::identifiers::{ConnectionId, StreamId, UserId};
use lib_protocol::state::StateReader;
use lib_transport::StreamTransport;
use lib_transport::stream::Kind;
use lib_transport::stream::opened::OpenedStreams;
use rustc_hash::{FxBuildHasher, FxHashMap};

use crate::channel::StreamEventRx;
use crate::client::OrchestratorClient;
use crate::error::Result;
use crate::state::ConnectionState;

/// Identity of a connected peer, produced by `ServiceRole::handshake`.
#[derive(Debug, Clone)]
pub struct AuthContext {
    pub user_id: UserId,
    pub perm_mask: PermMask,
}

/// Per-connection stream limits, keyed by `Kind`.
///
/// Deny-by-default: a kind not listed via `set` is forbidden (limit = 0).
/// `StreamBudget::permissive()` flips the default to unlimited for kinds
/// not listed — use it only when the kind set is fixed and forgetting
/// `set` is harmless.
#[derive(Debug, Clone, Default)]
pub struct StreamBudget {
    per_kind: FxHashMap<Kind, u8>,
    unlimited_default: bool,
}

impl StreamBudget {
    /// Deny-by-default: every kind must be allowed explicitly via `set`.
    pub fn new() -> Self {
        Self {
            per_kind: FxHashMap::default(),
            unlimited_default: false,
        }
    }

    /// Allow every kind not explicitly limited (`u8::MAX`).
    pub fn permissive() -> Self {
        Self {
            per_kind: FxHashMap::default(),
            unlimited_default: true,
        }
    }

    /// Explicitly unlimited a kind (no-op difference from `set(kind, u8::MAX)`).
    pub fn allow(&mut self, kind: Kind) {
        self.per_kind.insert(kind, u8::MAX);
    }

    pub fn set(&mut self, kind: Kind, limit: u8) {
        self.per_kind.insert(kind, limit);
    }

    pub fn limit_for(&self, kind: Kind) -> u8 {
        self.per_kind
            .get(&kind)
            .copied()
            .unwrap_or(if self.unlimited_default { u8::MAX } else { 0 })
    }
}

/// What `ServiceRole::handshake` returns once it has decided the outcome.
///
/// The framework takes it from here: registers `conn_id` + `state` in
/// `ServiceState`, sends `response` on the control stream, opens every
/// `opened_streams` entry through the transport's raw open, and spawns a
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
/// transport halves to drive the wire.
pub struct StreamContext<T: StreamTransport, S: ServiceRole> {
    pub conn: ConnectionId,
    pub stream_id: StreamId,
    pub kind: Kind,
    pub state: StateReader<S::State>,
    pub orchestrator: OrchestratorClient<S>,
    pub events: StreamEventRx<S>,
    pub send: T::Send,
    pub recv: T::Recv,
}

/// What differs between services.
///
/// Methods split into two groups:
///
/// - **Lifecycle** — `handshake` (decide who the peer is and what to
///   open), `build_handler` (drive a stream to completion), plus
///   `new_orchestrator_state` to wire the service's own state into the
///   framework. Each is called exactly once per connection / stream.
///
/// - **State** — `update_perm_mask` has a default implementation via
///   [`ConnectionState::base_mut`] — services do not override it unless
///   they need side effects on `perm_mask` change.
pub trait ServiceRole: Send + Sync + Sized + 'static {
    // ===== Tuning =====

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

    /// How long `run_handshake` waits for `S::handshake` before closing
    /// the session. A stuck `handshake` holds a live session and its
    /// resources — bound it.
    const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);

    /// How long to keep a resume entry after disconnection.
    ///
    /// - `Duration::ZERO` — resume disabled (entries reaped immediately on
    ///   disconnect).
    /// - Non-zero — entries kept up to `RESUME_TTL` after the connection is
    ///   unregistered, allowing a client to resume with the same hash.
    const RESUME_TTL: Duration = Duration::from_secs(0);

    // ===== Associated types =====

    /// Per-connection state. Must implement [`ConnectionState`] — either
    /// use [`BaseConnectionState`] directly, or wrap it.
    type State: ConnectionState;
    type OrchestratorState: Send + 'static;

    type ControlIn: EnvelopePayload + Send + Unpin + 'static;
    type ControlOut: EnvelopePayload + Clone + Send + Unpin + 'static;
    type StreamCommand: EnvelopePayload + Send + Unpin + 'static;
    type StreamEvent: EnvelopePayload + Clone + Send + Unpin + 'static;
    type InternalEvent: Send + Unpin + 'static;

    // ===== Lifecycle =====

    fn handshake<'a, T: StreamTransport>(
        client_hello: Bytes,
        addr: SocketAddr,
        ks: &'a Arc<KeyStore>,
        transport: &'a T,
    ) -> impl Future<Output = Result<HandshakeOutcome<Self>>> + Send + 'a;

    fn new_orchestrator_state() -> Self::OrchestratorState;

    fn build_handler<T: StreamTransport>(
        ctx: StreamContext<T, Self>,
    ) -> impl Future<Output = ()> + Send + 'static;

    /// Apply a new perm_mask on the connection state.
    ///
    /// Default writes to `state.base_mut().perm_mask`. Services that need
    /// side effects on auth change override this.
    fn update_perm_mask(state: &mut Self::State, perm_mask: PermMask) {
        state.base_mut().perm_mask = perm_mask;
    }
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
    fn unknown_kind_is_zero_by_default() {
        // Deny-by-default: kinds not listed via `set` are forbidden.
        let b = StreamBudget::new();
        assert_eq!(b.limit_for(Kind::new(999)), 0);
    }

    #[test]
    fn permissive_unknown_kind_is_unlimited() {
        let b = StreamBudget::permissive();
        assert_eq!(b.limit_for(Kind::new(999)), u8::MAX);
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
        // `set(kind, 0)` explicitly forbids the kind — in any mode.
        let mut b = StreamBudget::new();
        b.set(Kind::new(5), 0);
        assert_eq!(b.limit_for(Kind::new(5)), 0);

        let mut b = StreamBudget::permissive();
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
        assert_eq!(b.limit_for(Kind::new(8)), 0); // unlisted → denied
    }

    #[test]
    fn permissive_zero_set_overrides_default() {
        // Permissive defaults to unlimited, but an explicit `set(kind, 0)`
        // still forbids that kind — the map entry wins over the default.
        let mut b = StreamBudget::permissive();
        b.set(Kind::new(5), 1);
        b.set(Kind::new(5), 3);
        assert_eq!(b.limit_for(Kind::new(5)), 3);
        assert_eq!(b.limit_for(Kind::new(0)), u8::MAX);
        assert_eq!(b.limit_for(Kind::new(7)), u8::MAX);
    }

    #[test]
    fn allow_sets_unlimited() {
        let mut b = StreamBudget::new();
        b.allow(Kind::new(5));
        assert_eq!(b.limit_for(Kind::new(5)), u8::MAX);
        // Other kinds remain denied.
        assert_eq!(b.limit_for(Kind::new(999)), 0);
    }

    #[test]
    fn clone_preserves_mode() {
        let mut a = StreamBudget::permissive();
        a.set(Kind::new(5), 2);
        let b = a.clone();
        assert_eq!(b.limit_for(Kind::new(5)), 2);
        assert_eq!(b.limit_for(Kind::new(999)), u8::MAX);
    }
}
