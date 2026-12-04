//! `VoiceControlHandler` — thin adapter between the wire voice-control stream
//! and the orchestrator. Everything stateful lives in `ServiceState`; this
//! handler only parses wire commands and forwards `InboundMessage::Stream`
//! to the orchestrator, plus drains `StreamEvent<S>` sent by the orchestrator.

use lib_models::voice_control::VoiceControlCommand;
use lib_protocol::Envelope;
use lib_protocol::handler::Handler;
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::StateReader;
use lib_transport::StreamTransport;
use service_framework::stream::models::{VoiceControlReader, VoiceControlWriter};
use service_framework::{
    InboundMessage, OrchestratorClient, OutboundMessage, ServiceRole, StreamEvent, StreamEventRx,
};
use tracing::{debug, error, warn};

use crate::state::{ConnectionPhase, ConnectionState};
use crate::{Error, Result, VoiceService};

pub enum VoiceControlMsg {
    Inbound(VoiceControlCommand),
    Event(StreamEvent<VoiceService>),
}

pub struct VoiceControlHandler<T: StreamTransport + 'static> {
    conn: ConnectionId,
    key: StreamId,
    orchestrator: OrchestratorClient<VoiceService>,
    events: StreamEventRx<VoiceService>,
    reader: VoiceControlReader<T>,
    writer: VoiceControlWriter<T>,
    state: StateReader<ConnectionState>,
}

impl<T: StreamTransport + 'static> VoiceControlHandler<T> {
    pub fn new(
        conn: ConnectionId,
        key: StreamId,
        orchestrator: OrchestratorClient<VoiceService>,
        events: StreamEventRx<VoiceService>,
        reader: VoiceControlReader<T>,
        writer: VoiceControlWriter<T>,
        state: StateReader<ConnectionState>,
    ) -> Self {
        Self {
            conn,
            key,
            orchestrator,
            events,
            reader,
            writer,
            state,
        }
    }
}

impl<T: StreamTransport + 'static> Handler for VoiceControlHandler<T> {
    type Error = Error;
    type Message = VoiceControlMsg;

    async fn receive(&mut self) -> Result<Option<VoiceControlMsg>> {
        let Self { events, reader, .. } = self;

        tokio::select! {
            msg = reader.receive_message::<VoiceControlCommand>() => match msg {
                Ok(Some(m)) => Ok(Some(VoiceControlMsg::Inbound(m.envelope.payload))),
                Ok(None) | Err(lib_transport::Error::Eof) => {
                    debug!(conn = %self.conn, key = %self.key, "voice_control closed by peer");
                    Ok(None)
                }
                Err(e) => {
                    error!(conn = %self.conn, key = %self.key, "voice_control read: {e}");
                    Ok(None)
                }
            },
            ev = events.recv() => match ev {
                Ok(e) => Ok(Some(VoiceControlMsg::Event(e))),
                Err(_) => Ok(None),
            }
        }
    }

    async fn handle(&mut self, msg: VoiceControlMsg) -> Result<bool> {
        match msg {
            VoiceControlMsg::Inbound(cmd) => {
                if self.state.get().phase != ConnectionPhase::Active {
                    warn!(conn = %self.conn, key = %self.key, "ignored: not active");
                    return Ok(false);
                }
                self.orchestrator
                    .inbound(
                        self.conn,
                        InboundMessage::Stream {
                            stream_id: self.key,
                            cmd,
                        },
                    )
                    .await?;
                Ok(false)
            }
            // Stream outbound — encode and write. This is what `Action::SendStream`
            // from the orchestrator lands on.
            VoiceControlMsg::Event(StreamEvent::Outbound(OutboundMessage::Stream(event))) => {
                let envelope = Envelope::new(event);
                self.writer.send_message(&envelope).await?;
                Ok(false)
            }
            // Control outbound on a non-control stream — should not happen,
            // framework routes Control events to the master. Drop.
            VoiceControlMsg::Event(StreamEvent::Outbound(OutboundMessage::Control(_))) => {
                debug!(conn = %self.conn, key = %self.key, "control event on child stream, dropped");
                Ok(false)
            }
            // ChildClosed is routed to the master's slot, not here.
            VoiceControlMsg::Event(StreamEvent::ChildClosed { .. }) => Ok(false),
            VoiceControlMsg::Event(StreamEvent::Close) => Ok(true),
        }
    }

    async fn on_error(&mut self, error: Self::Error) -> bool {
        warn!(conn = %self.conn, key = %self.key, "voice_control: {error}");
        true
    }

    fn display_name() -> &'static str {
        "VoiceControlHandler"
    }
}
