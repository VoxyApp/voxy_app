use std::time::{Instant, SystemTime, UNIX_EPOCH};

use lib_protocol::handler::Handler;
use lib_protocol::state::StateHandle;
use lib_protocol::{Envelope, Message, StreamType};
use lib_quic::{Session, stream::QuicStream};
use lib_services::gateway::{GatewayCommand, GatewayEvent, GatewayEventType::ServerHello};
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

async fn run_handshake(session: Session, state: InnerState) -> Result<()> {
    let addr = session.remote_address();

    // 1. Accept control stream
    let (stream_type, send, recv) = QuicStream::accept_bi_with_type(&session).await?;
    if stream_type != StreamType::Control {
        return Err(Error::Internal(format!(
            "expected Control, got {stream_type:?}"
        )));
    }
    let (mut control_reader, mut control_writer) =
        QuicStream::control_from_parts(send, recv, true)?;

    // 2. ClientHello
    let Some(Message { envelope, .. }) = control_reader.receive_message::<GatewayCommand>().await?
    else {
        return Err(Error::Internal("client closed control before hello".into()));
    };
    let GatewayCommand::Connect {
        protocol_version,
        auth_token,
        wanted_streams: _wanted_streams,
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

    // 4. Build shared connection state
    let id = lib_protocol::identifiers::ConnectionId::new(user_id);
    let state_handle = StateHandle::new(ConnectionState {
        id,
        user_id,
        addr,
        perm_mask: access.perm_mask,
        connected_at: Instant::now(),
        phase: ConnectionPhase::Handshaking,
    });
    let (mut state_writer, state_reader) = state_handle.split();

    // 5. Register
    // TODO: derive budget from `wanted_streams`.
    let budget = StreamBudget::DEFAULT;
    let resume_hash = resume_secret.as_ref().map(|s| s.hash());

    let (conn_tx, conn_rx) = conn_channel(1024);
    let outcome = state
        .service
        .register(state_reader, budget, resume_hash, conn_tx.clone())
        .await?;

    // 6. Guard
    let _guard = ConnGuard::new(id, state.service.raw());

    // 7. ServerHello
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
        opened_streams: vec![],
        protocol_versions: protocol_version,
        perm_mask: access.perm_mask,
    });
    control_writer.send_message(&server_hello).await?;
    info!(conn = %id, "server hello sent");

    // 8. Handshake complete
    state_writer.modify(|s| s.phase = ConnectionPhase::Active);

    // 9. Spawn Connection supervisor
    let connection = Connection::new(
        id,
        session,
        state.service.clone(),
        conn_rx,
        budget,
        state_writer,
    );
    let mut conn_handle = tokio::spawn(connection.run_loop());

    // 10. Control loop (concurrent with Connection)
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

    // 11. Shutdown
    let _ = conn_tx.try_send(ConnectionCommand::Shutdown);
    let _ = conn_handle.await;
    Ok(())
}
