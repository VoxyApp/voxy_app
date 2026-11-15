use lib_protocol::handler::Handler;
use lib_protocol::identifiers::{ConnectionId, StreamId, UserId};
use lib_protocol::state::StateReader;
use lib_services::gateway::GatewayCommand;
use lib_services::stream::kinds::{VoiceControlReader, VoiceControlWriter};
use tracing::{debug, error, warn};

use crate::Error;
use crate::Result;
use crate::app::channel::StreamEventRx;
use crate::app::client::ServiceClient;
use crate::app::event::{InboundMessage, StreamEvent};
use crate::app::state::{ConnectionPhase, ConnectionState};

pub enum VoiceControlMsg {
    Inbound(GatewayCommand),
    Event(StreamEvent),
}

pub struct VoiceControlHandler {
    conn: ConnectionId,
    key: StreamId,
    service: ServiceClient,
    event_rx: StreamEventRx,
    reader: VoiceControlReader,
    _writer: VoiceControlWriter,
    state: StateReader<ConnectionState>,
}

impl VoiceControlHandler {
    pub fn new(
        conn: ConnectionId,
        key: StreamId,
        service: ServiceClient,
        event_rx: StreamEventRx,
        reader: VoiceControlReader,
        writer: VoiceControlWriter,
        state: StateReader<ConnectionState>,
    ) -> Self {
        Self {
            conn,
            key,
            service,
            event_rx,
            reader,
            _writer: writer,
            state,
        }
    }

    pub fn user_id(&self) -> UserId {
        self.state.get().user_id
    }

    pub fn is_active(&self) -> bool {
        self.state.get().phase == ConnectionPhase::Active
    }
}

impl Handler for VoiceControlHandler {
    type Error = Error;
    type Message = VoiceControlMsg;

    async fn receive(&mut self) -> Result<Option<VoiceControlMsg>> {
        let Self {
            event_rx, reader, ..
        } = self;

        tokio::select! {
            msg = reader.receive_message::<GatewayCommand>() => match msg {
                Ok(Some(m)) => Ok(Some(VoiceControlMsg::Inbound(m.envelope.payload))),
                Ok(None) => Ok(None),
                Err(lib_quic::Error::Eof) => {
                    // Clean stream close — peer sent FIN. Not an error.
                    debug!(conn = %self.conn, key = %self.key, "stream closed by peer");
                    Ok(None)
                }
                Err(e) => {
                    error!(conn = %self.conn, key = %self.key, "read error: {e}");
                    Ok(None)
                }
            },
            ev = event_rx.recv() => match ev {
                Ok(e) => Ok(Some(VoiceControlMsg::Event(e))),
                Err(_) => Ok(None),
            }
        }
    }

    async fn handle(&mut self, msg: VoiceControlMsg) -> Result<bool> {
        match msg {
            VoiceControlMsg::Inbound(payload) => {
                let phase = self.state.get().phase;
                if phase != ConnectionPhase::Active {
                    warn!(conn = %self.conn, key = %self.key, ?phase, "ignored: not active");
                    return Ok(false);
                }

                self.service
                    .inbound(
                        self.conn,
                        InboundMessage::VoiceControl {
                            key: self.key,
                            msg: payload,
                        },
                    )
                    .await?;
                Ok(false)
            }
            VoiceControlMsg::Event(StreamEvent::Outbound(msg)) => match msg {},
            // ChildClosed is routed to the master (Control), never to a child.
            // If it reaches a VoiceControl, the topology in `Connection` is
            // wrong — log and ignore rather than crash the connection.
            VoiceControlMsg::Event(StreamEvent::ChildClosed { stream_id, ty }) => {
                warn!(
                    conn = %self.conn,
                    key = %self.key,
                    child = %stream_id,
                    ?ty,
                    "unexpected ChildClosed on child stream",
                );
                Ok(false)
            }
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
