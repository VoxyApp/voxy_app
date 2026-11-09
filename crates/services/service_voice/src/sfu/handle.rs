//! `handle_connection` — точка входа SFU для одного QUIC-соединения.

use crate::sfu::actor::{CommandPump, EventPump, IncomingVoice};
use crate::sfu::channel::{OwnedCmdRx, OwnedCmdRxAsync, OwnedCmdTx, OwnedCommand};
use crate::sfu::state::SfuState;
use crossfire::mpsc;
use lib_protocol::StreamType;
use lib_protocol::handler::Handler;
use lib_quic::Session;
use lib_quic::datagram::Datagram;
use lib_quic::stream::QuicStream;
use lib_services::voice_control::ClientId;
use tracing::{info, warn};

pub async fn handle_connection(session: Session, state: SfuState) -> lib_quic::Result<()> {
    let client_id = ClientId::new();
    let room = state.room.clone();
    let display_name = "peer".to_string();

    // 1. Datagram receiver — pass-through
    let voice_receiver = Datagram::receiver_only(session.clone());

    // 2. Канал координатор → IncomingVoice
    let (owned_cmd_tx, owned_cmd_rx): (OwnedCmdTx, OwnedCmdRx) =
        mpsc::bounded_blocking::<OwnedCommand>(64);

    let incoming = IncomingVoice::new(voice_receiver, owned_cmd_rx);
    let incoming_task = tokio::spawn(incoming.run_loop());

    // 3. Регистрация — snapshot + event_stream
    let registered = match room
        .register_client(client_id, display_name, session.clone(), owned_cmd_tx)
        .await
    {
        Ok(r) => r,
        Err(e) => {
            warn!(%client_id, ?e, "register_client failed");
            incoming_task.abort();
            return Ok(());
        }
    };

    // 4. Ждём VoiceControl stream
    let mut voice_task = None;
    while let Ok((stream_type, send, recv)) = QuicStream::accept_bi_with_type(&session).await {
        if let StreamType::VoiceControl = stream_type {
            let (reader, writer) = QuicStream::voice_control_from_parts(send, recv, false)?;

            let cmd_pump = CommandPump::new(reader, room.clone(), client_id);
            let evt_pump = EventPump::new(writer, registered.snapshot, registered.event_stream);

            voice_task = Some(tokio::spawn(async move {
                tokio::select! {
                    _ = cmd_pump.run_loop() => info!(%client_id, "command pump finished"),
                    _ = evt_pump.run_loop() => info!(%client_id, "event pump finished"),
                }
            }));
            break;
        }
    }

    // 5. Teardown
    if let Some(t) = voice_task {
        let _ = t.await;
    }
    incoming_task.abort();
    room.unregister_client(client_id).await;
    Ok(())
}
