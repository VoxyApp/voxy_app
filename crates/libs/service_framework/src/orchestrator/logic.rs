use std::net::SocketAddr;

use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_transport::stream::Kind;

use crate::action::Action;
use crate::command::DisconnectReason;
use crate::role::{AuthContext, ServiceRole};

pub trait OrchestratorLogic<S: ServiceRole>: Send + 'static {
    fn on_peer_connected(
        state: &mut S::OrchestratorState,
        conn: ConnectionId,
        auth: AuthContext,
        addr: SocketAddr,
    ) -> Vec<Action<S>>;

    fn on_peer_disconnected(
        state: &mut S::OrchestratorState,
        conn: ConnectionId,
        reason: DisconnectReason,
    ) -> Vec<Action<S>>;

    fn on_stream_opened(
        state: &mut S::OrchestratorState,
        conn: ConnectionId,
        stream_id: StreamId,
        kind: Kind,
    ) -> Vec<Action<S>>;

    fn on_stream_closed(
        state: &mut S::OrchestratorState,
        conn: ConnectionId,
        stream_id: StreamId,
    ) -> Vec<Action<S>>;

    fn on_control_command(
        state: &mut S::OrchestratorState,
        conn: ConnectionId,
        cmd: S::ControlIn,
    ) -> Vec<Action<S>>;

    fn on_stream_command(
        state: &mut S::OrchestratorState,
        conn: ConnectionId,
        stream_id: StreamId,
        cmd: S::StreamCommand,
    ) -> Vec<Action<S>>;

    fn on_internal(state: &mut S::OrchestratorState, event: S::InternalEvent) -> Vec<Action<S>>;
}
