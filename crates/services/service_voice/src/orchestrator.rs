//! Business-logic entry points. Empty for now — no rooms yet, just logs.
//! Fill in `on_*` as room/voice features land.

use std::net::SocketAddr;

use lib_models::gateway::GatewayCommand;
use lib_models::voice_control::VoiceControlCommand;
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_transport::stream::Kind;
use service_framework::{Action, AuthContext, DisconnectReason, OrchestratorLogic};
use tracing::debug;

use crate::VoiceService;

#[derive(Default)]
pub struct VoiceOrchestratorState {
    // future: rooms, peers, sources, subscriptions
}

pub struct VoiceOrchestrator;

impl OrchestratorLogic<VoiceService> for VoiceOrchestrator {
    fn on_peer_connected(
        _state: &mut VoiceOrchestratorState,
        conn: ConnectionId,
        auth: AuthContext,
        addr: SocketAddr,
    ) -> Vec<Action<VoiceService>> {
        debug!(%conn, user_id = %auth.user_id, %addr, "orchestrator: peer connected");
        vec![]
    }

    fn on_peer_disconnected(
        _state: &mut VoiceOrchestratorState,
        conn: ConnectionId,
        reason: DisconnectReason,
    ) -> Vec<Action<VoiceService>> {
        debug!(%conn, ?reason, "orchestrator: peer disconnected");
        vec![]
    }

    fn on_stream_opened(
        _state: &mut VoiceOrchestratorState,
        conn: ConnectionId,
        stream_id: StreamId,
        kind: Kind,
    ) -> Vec<Action<VoiceService>> {
        debug!(%conn, %stream_id, %kind, "orchestrator: stream opened");
        vec![]
    }

    fn on_stream_closed(
        _state: &mut VoiceOrchestratorState,
        conn: ConnectionId,
        stream_id: StreamId,
    ) -> Vec<Action<VoiceService>> {
        debug!(%conn, %stream_id, "orchestrator: stream closed");
        vec![]
    }

    fn on_control_command(
        _state: &mut VoiceOrchestratorState,
        conn: ConnectionId,
        cmd: GatewayCommand,
    ) -> Vec<Action<VoiceService>> {
        debug!(%conn, ?cmd, "orchestrator: control command");
        vec![]
    }

    fn on_stream_command(
        _state: &mut VoiceOrchestratorState,
        conn: ConnectionId,
        stream_id: StreamId,
        cmd: VoiceControlCommand,
    ) -> Vec<Action<VoiceService>> {
        debug!(%conn, %stream_id, ?cmd, "orchestrator: voice control command");
        vec![]
    }

    fn on_internal(
        _state: &mut VoiceOrchestratorState,
        event: std::convert::Infallible,
    ) -> Vec<Action<VoiceService>> {
        match event {}
    }
}
