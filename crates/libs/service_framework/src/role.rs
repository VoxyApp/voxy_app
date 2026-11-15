use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;

use lib_auth::token::keystore::KeyStore;
use lib_protocol::PermMask;
use lib_protocol::ResumeHash;
use lib_protocol::identifiers::{ConnectionId, StreamId, UserId};
use lib_protocol::state::StateReader;
use lib_quic::stream::Kind;
use lib_quic::stream::opened::OpenedStream;
use lib_quic::stream::opened::OpenedStreams;
use lib_quic::{RecvStream, SendStream, Session};
use rustc_hash::FxHashMap;

use crate::channel::StreamEventRx;
use crate::client::OrchestratorClient;
use crate::error::Result;

pub type Bytes = lib_protocol::bytes::Bytes;

#[derive(Debug, Clone)]
pub struct AuthContext {
    pub user_id: UserId,
    pub perm_mask: PermMask,
}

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

pub struct HandshakeOutcome<S: ServiceRole> {
    pub conn_id: ConnectionId,
    pub auth: AuthContext,
    pub state: S::State,
    pub opened_streams: OpenedStreams,
    pub response: S::ControlOut,
    pub budget: StreamBudget,
    pub resume_hash: Option<ResumeHash>,
}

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

pub trait ServiceRole: Send + Sync + Sized + 'static {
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
}
