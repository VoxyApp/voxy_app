//! `VoiceService` — the service role: what differs from other services.
//!
//! Wire types (`GatewayCommand`, `GatewayEvent`, `VoiceControlCommand`,
//! `VoiceControlEvent`) come from `lib_models` and implement
//! `EnvelopePayload` via `define_service_*`. Framework handles lifecycle,
//! channels, control handler, stream supervision, and wire codec; this
//! file provides only the voice-specific bits: handshake and kind → build.

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use lib_auth::token::keystore::KeyStore;
use lib_models::gateway::{GatewayCommand, GatewayEvent, ProtocolVersions};
use lib_models::voice_control::{VoiceControlCommand, VoiceControlEvent, VoiceControlKind};
use lib_protocol::crypto::random::{Random, TryRandom};
use lib_protocol::handler::Handler;
use lib_protocol::identifiers::{ConnectionId, StreamId, UserId};
use lib_protocol::{Message, ResumeHash, ResumeSecret};
use lib_transport::StreamTransport;
use lib_transport::stream::opened::{OpenedStream, OpenedStreams, WantedStream};
use lib_transport::stream::{Kind, StreamKind};
use service_framework::stream::CONTROL_KIND;
use service_framework::stream::models::{
    VoiceControlReader, VoiceControlStreamExt, VoiceControlWriter,
};
use service_framework::{
    AuthContext, Error, HandshakeOutcome, Result, ServiceRole, StreamBudget, StreamContext,
};
use tracing::warn;

use crate::state::{ConnectionPhase, ConnectionState};
use crate::streams::VoiceControlHandler;

#[derive(Clone)]
pub struct VoiceService;

impl ServiceRole for VoiceService {
    type State = ConnectionState;
    type OrchestratorState = crate::orchestrator::VoiceOrchestratorState;

    type ControlIn = GatewayCommand;
    type ControlOut = GatewayEvent;
    type StreamCommand = VoiceControlCommand;
    type StreamEvent = VoiceControlEvent;
    type InternalEvent = std::convert::Infallible;

    fn handshake<'a, T: StreamTransport>(
        client_hello: lib_protocol::bytes::Bytes,
        addr: SocketAddr,
        ks: &'a Arc<KeyStore>,
        _transport: &'a T,
    ) -> impl Future<Output = Result<HandshakeOutcome<Self>>> + Send + 'a {
        async move {
            // 1. Decode Connect
            let msg = Message::<GatewayCommand>::from_bytes(client_hello)
                .map_err(|e| Error::Protocol(format!("decode hello: {e:?}")))?;
            let GatewayCommand::Connect {
                protocol_version,
                auth_token,
                wanted_streams,
                resume_secret,
            } = msg.envelope.payload
            else {
                return Err(Error::Protocol("expected Connect".into()));
            };

            // 2. Auth
            let (_, payload) = ks
                .verify_token_bytes(auth_token)
                .map_err(|e| Error::Auth(format!("{e:?}")))?;
            let access = payload
                .as_access()
                .ok_or_else(|| Error::Auth("not an access token".into()))?;
            let user_id: UserId = access
                .user_id
                .ok_or_else(|| Error::Auth("missing user_id".into()))?;

            // 3. Budget + opened_streams. Server policy caps VoiceControl at 2.
            let voice_control = voice_control_from_wanted(&wanted_streams);

            let mut opened_streams = OpenedStreams::with_capacity(voice_control as usize);
            for _ in 0..voice_control {
                opened_streams.open(OpenedStream::new(VoiceControlKind::KIND, StreamId::rand()));
            }

            let mut budget = StreamBudget::new();
            budget.set(CONTROL_KIND, 1);
            budget.set(VoiceControlKind::KIND, voice_control);

            // 4. Resume
            let resume_hash: Option<ResumeHash> = resume_secret.as_ref().map(|s| s.hash());
            let resume_secret_out = ResumeSecret::generate()
                .map_err(|e| Error::Internal(format!("resume gen: {e:?}")))?;

            // 5. State
            let conn_id = ConnectionId::new(user_id);
            let state = ConnectionState {
                id: conn_id,
                user_id,
                addr,
                perm_mask: access.perm_mask,
                connected_at: Instant::now(),
                phase: ConnectionPhase::Active,
            };

            // 6. ServerHello
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);

            let response = GatewayEvent::ServerHello {
                connection_id: conn_id,
                resume_secret: resume_secret_out,
                server_time: now,
                next_auth_update: now + 3600,
                heartbeat_interval: 15,
                opened_streams: opened_streams.to_vec(),
                protocol_versions: protocol_version,
                perm_mask: access.perm_mask,
            };

            Ok(HandshakeOutcome {
                conn_id,
                auth: AuthContext {
                    user_id,
                    perm_mask: access.perm_mask,
                },
                state,
                opened_streams,
                response,
                budget,
                resume_hash,
            })
        }
    }

    fn new_orchestrator_state() -> Self::OrchestratorState {
        crate::orchestrator::VoiceOrchestratorState::default()
    }

    fn build_handler<T: StreamTransport>(
        ctx: StreamContext<T, Self>,
    ) -> impl Future<Output = ()> + Send + 'static {
        async move {
            if ctx.kind == VoiceControlKind::KIND {
                let (reader, writer) =
                    T::voice_control_from_parts(ctx.send, ctx.recv, ctx.stream_id, true);

                let handler = VoiceControlHandler::<T>::new(
                    ctx.conn,
                    ctx.stream_id,
                    ctx.orchestrator.clone(),
                    ctx.events,
                    reader,
                    writer,
                    ctx.state,
                );
                handler.run_loop().await;
            } else {
                warn!(kind = %ctx.kind, "build_handler: unknown kind");
            }
        }
    }
}

/// Count of `VoiceControl` entries in `wanted_streams`, clamped to server
/// policy (`2`). Sole translation from "client wish" → "server decision".
fn voice_control_from_wanted(wanted: &[WantedStream]) -> u8 {
    wanted
        .iter()
        .filter(|w| w.kind == VoiceControlKind::KIND)
        .count()
        .min(2) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_models::StreamType;

    fn wanted_n(kind: Kind, n: usize) -> Vec<WantedStream> {
        (0..n).map(|_| WantedStream::new(kind)).collect()
    }

    #[test]
    fn empty_wanted_yields_zero() {
        assert_eq!(voice_control_from_wanted(&[]), 0);
    }

    #[test]
    fn one_wanted_yields_one() {
        assert_eq!(
            voice_control_from_wanted(&wanted_n(VoiceControlKind::KIND, 1)),
            1,
        );
    }

    #[test]
    fn clamps_at_cap() {
        assert_eq!(
            voice_control_from_wanted(&wanted_n(VoiceControlKind::KIND, 5)),
            2,
        );
    }

    #[test]
    fn other_kinds_do_not_count() {
        let mut wanted = wanted_n(StreamType::Chat.kind(), 3);
        wanted.push(WantedStream::new(StreamType::Chat.kind()));
        assert_eq!(voice_control_from_wanted(&wanted), 0);
    }

    #[test]
    fn mixed_counts_only_voice_control() {
        let mut wanted = wanted_n(StreamType::Chat.kind(), 2);
        wanted.extend(wanted_n(VoiceControlKind::KIND, 1));
        wanted.push(WantedStream::new(StreamType::Chat.kind()));
        assert_eq!(voice_control_from_wanted(&wanted), 1);
    }
}
