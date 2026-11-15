//! `VoiceControlHandler` — thin adapter between the wire voice-control stream
//! and the orchestrator. Everything stateful lives in `ServiceState`; this
//! handler only parses wire commands and forwards `InboundMessage::Stream`
//! to the orchestrator, plus drains `StreamEvent<S>` sent by the orchestrator.

use lib_models::gateway::GatewayCommand;
use lib_models::voice_control::{VoiceControlReader, VoiceControlWriter};
use lib_protocol::handler::Handler;
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::StateReader;
use service_framework::{
    InboundMessage, OrchestratorClient, ServiceRole, StreamEvent, StreamEventRx,
};
use tracing::{debug, error, warn};

use crate::state::{ConnectionPhase, ConnectionState};
use crate::{Error, Result, VoiceService};

pub enum VoiceControlMsg {
    Inbound(GatewayCommand),
    Event(StreamEvent<VoiceService>),
}

pub struct VoiceControlHandler {
    conn: ConnectionId,
    key: StreamId,
    orchestrator: OrchestratorClient<VoiceService>,
    events: StreamEventRx<VoiceService>,
    reader: VoiceControlReader,
    _writer: VoiceControlWriter,
    state: StateReader<ConnectionState>,
}

impl VoiceControlHandler {
    pub fn new(
        conn: ConnectionId,
        key: StreamId,
        orchestrator: OrchestratorClient<VoiceService>,
        events: StreamEventRx<VoiceService>,
        reader: VoiceControlReader,
        writer: VoiceControlWriter,
        state: StateReader<ConnectionState>,
    ) -> Self {
        Self {
            conn,
            key,
            orchestrator,
            events,
            reader,
            _writer: writer,
            state,
        }
    }
}

impl Handler for VoiceControlHandler {
    type Error = Error;
    type Message = VoiceControlMsg;

    async fn receive(&mut self) -> Result<Option<VoiceControlMsg>> {
        let Self { events, reader, .. } = self;

        tokio::select! {
            msg = reader.receive_message::<GatewayCommand>() => match msg {
                Ok(Some(m)) => Ok(Some(VoiceControlMsg::Inbound(m.envelope.payload))),
                Ok(None) | Err(lib_quic::Error::Eof) => {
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
            VoiceControlMsg::Inbound(payload) => {
                if self.state.get().phase != ConnectionPhase::Active {
                    warn!(conn = %self.conn, key = %self.key, "ignored: not active");
                    return Ok(false);
                }
                self.orchestrator
                    .inbound(
                        self.conn,
                        self.key,
                        InboundMessage::Stream {
                            stream_id: self.key,
                            cmd: payload,
                        },
                    )
                    .await?;
                Ok(false)
            }
            VoiceControlMsg::Event(StreamEvent::Outbound(_)) => Ok(false),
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
