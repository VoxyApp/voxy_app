use lib_protocol::crypto::random::Random;
use lib_protocol::handler::Handler;
use lib_protocol::identifiers::StreamId;
use lib_protocol::state::StateHandle;
use lib_protocol::{Envelope, Message};
use lib_quic::{Session, stream::QuicStream};
use lib_services::gateway::{
    GatewayCommand, GatewayEvent, GatewayEventType::ServerHello, OpenedStream,
};
use lib_services::stream_kinds::ControlStreamExt;
use lib_services::stream_type::StreamType;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tracing::{debug, error, info};

use crate::Error;
use crate::Result;
use crate::app::channel::conn_channel;
use crate::app::command::ConnectionCommand;
use crate::app::connection::{Connection, InnerState};
use crate::app::event::InboundMessage;
use crate::app::guards::ConnGuard;
use crate::app::ids::StreamBudget;
use crate::app::state::{ConnectionPhase, ConnectionState};

pub async fn handle_connection(session: Session, state: InnerState) -> lib_quic::Result<()> {
    if let Err(e) = run_handshake(session, state).await {
        error!("connection error: {e}");
    }
    Ok(())
}

fn opened_from_budget(budget: &StreamBudget) -> Vec<OpenedStream> {
    let mut out = Vec::with_capacity(budget.voice_control as usize);
    for _ in 0..budget.voice_control {
        out.push(OpenedStream::new(
            StreamType::VoiceControl,
            StreamId::rand(),
        ));
    }
    out
}

async fn run_handshake(session: Session, state: InnerState) -> Result<()> {
    let addr = session.remote_address();

    // 1. Accept Control (client-initiated, the only allowed client stream).
    let (prefix, send, recv) = QuicStream::accept_bi_raw(&session).await?;
    if StreamType::Control != prefix.kind {
        return Err(Error::Internal(format!(
            "expected Control kind={}, got {}",
            StreamType::Control,
            prefix.kind
        )));
    }
    let (mut control_reader, mut control_writer) =
        QuicStream::control_from_parts(send, recv, prefix.id, true);

    // 2. ClientHello
    let Some(Message { envelope, .. }) = control_reader.receive_message::<GatewayCommand>().await?
    else {
        return Err(Error::Internal("client closed control before hello".into()));
    };
    let GatewayCommand::Connect {
        protocol_version,
        auth_token,
        wanted_streams,
        resume_secret,
    } = envelope.payload
    else {
        return Err(Error::Internal("expected Connect".into()));
    };

    // 3. Auth
    let (_, payload) = state.ks.verify_token_bytes(auth_token)?;
    let Some(access) = payload.as_access() else {
        return Err(Error::Internal("not an access token".into()));
    };
    let Some(user_id) = access.user_id else {
        return Err(Error::Internal("missing user_id".into()));
    };

    // 4. Budget + opened_streams (server decides what to open).
    let budget = StreamBudget::from_wanted(&wanted_streams);
    let opened_streams = opened_from_budget(&budget);
    info!(
        conn.user_id = %user_id,
        voice_control = budget.voice_control,
        "budget from wanted_streams",
    );

    // 5. Shared connection state
    let id = lib_protocol::identifiers::ConnectionId::new(user_id);
    let state_handle = StateHandle::new(ConnectionState {
        id,
        user_id,
        addr,
        perm_mask: access.perm_mask,
        connected_at: Instant::now(),
        phase: ConnectionPhase::Handshaking,
        opened_streams: opened_streams.clone(),
    });
    let (mut state_writer, state_reader) = state_handle.split();

    // 6. Register
    let resume_hash = resume_secret.as_ref().map(|s| s.hash());
    let (conn_tx, conn_rx) = conn_channel(1024);
    let outcome = state
        .service
        .register(state_reader, budget, resume_hash, conn_tx.clone())
        .await?;

    // 7. Guard
    let _guard = ConnGuard::new(id, state.service.raw());

    // 8. ServerHello
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let server_hello = Envelope::new(GatewayEvent::ServerHello {
        connection_id: id,
        resume_secret: outcome.resume_secret,
        server_time: now,
        next_auth_update: now + 3600,
        heartbeat_interval: 15,
        opened_streams,
        protocol_versions: protocol_version,
        perm_mask: access.perm_mask,
    });
    control_writer.send_message(&server_hello).await?;
    info!(conn = %id, "server hello sent");

    // 9. Handshake complete
    state_writer.modify(|s| s.phase = ConnectionPhase::Active);

    // 10. Spawn Connection supervisor — its `on_open` opens all streams.
    let connection = Connection::new(
        id,
        session,
        state.service.clone(),
        conn_rx,
        budget,
        state_writer,
    );
    let mut conn_handle = tokio::spawn(connection.run_loop());

    // 11. Control loop
    loop {
        tokio::select! {
            msg = control_reader.receive_message::<GatewayCommand>() => {
                match msg {
                    Ok(Some(m)) => {
                        if let Err(e) = state
                            .service
                            .inbound(id, InboundMessage::Control(m.envelope.payload))
                            .await
                        {
                            error!(conn = %id, "control inbound error: {e}");
                            break;
                        }
                    }
                    Ok(None) => {
                        debug!(conn = %id, "control closed by peer");
                        break;
                    }
                    Err(e) => {
                        error!(conn = %id, "control read error: {e}");
                        break;
                    }
                }
            }
            res = &mut conn_handle => {
                match res {
                    Ok(()) => debug!(conn = %id, "connection worker finished"),
                    Err(e) => error!(conn = %id, "connection worker join error: {e}"),
                }
                break;
            }
        }
    }

    // 12. Shutdown
    let _ = conn_tx.try_send(ConnectionCommand::Shutdown);
    let _ = conn_handle.await;
    Ok(())
}
