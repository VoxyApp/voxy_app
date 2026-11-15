use lib_protocol::handler::Handler;
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::StateReader;
use lib_services::gateway::GatewayCommand;
use lib_services::stream::kinds::{ControlReader, ControlWriter};
use tracing::{debug, error, info, warn};

use crate::Error;
use crate::Result;
use crate::app::channel::StreamEventRx;
use crate::app::client::ServiceClient;
use crate::app::event::{InboundMessage, StreamEvent};
use crate::app::state::{ConnectionPhase, ConnectionState};

pub enum ControlMsg {
    Inbound(GatewayCommand),
    Event(StreamEvent),
}

pub struct ControlHandler {
    conn: ConnectionId,
    stream_id: StreamId,
    service: ServiceClient,
    event_rx: StreamEventRx,
    reader: ControlReader,
    _writer: ControlWriter,
    state: StateReader<ConnectionState>,
}

impl ControlHandler {
    pub fn new(
        conn: ConnectionId,
        stream_id: StreamId,
        service: ServiceClient,
        event_rx: StreamEventRx,
        reader: ControlReader,
        writer: ControlWriter,
        state: StateReader<ConnectionState>,
    ) -> Self {
        Self {
            conn,
            stream_id,
            service,
            event_rx,
            reader,
            _writer: writer,
            state,
        }
    }
}

impl Handler for ControlHandler {
    type Error = Error;
    type Message = ControlMsg;

    async fn receive(&mut self) -> Result<Option<ControlMsg>> {
        let Self {
            event_rx, reader, ..
        } = self;

        tokio::select! {
            msg = reader.receive_message::<GatewayCommand>() => match msg {
                Ok(Some(m)) => Ok(Some(ControlMsg::Inbound(m.envelope.payload))),
                Ok(None) => {
                    debug!(conn = %self.conn, "control stream closed by peer");
                    Ok(None)
                }
                Err(lib_quic::Error::Eof) => {
                    debug!(conn = %self.conn, "control stream closed by peer");
                    Ok(None)
                }
                Err(e) => {
                    error!(conn = %self.conn, "control read error: {e}");
                    Ok(None)
                }
            },
            ev = event_rx.recv() => match ev {
                Ok(e) => Ok(Some(ControlMsg::Event(e))),
                Err(_) => Ok(None),
            }
        }
    }

    async fn handle(&mut self, msg: ControlMsg) -> Result<bool> {
        match msg {
            ControlMsg::Inbound(payload) => {
                let phase = self.state.get().phase;
                if phase != ConnectionPhase::Active {
                    warn!(conn = %self.conn, ?phase, "ignored control: not active");
                    return Ok(false);
                }

                self.service
                    .inbound(self.conn, InboundMessage::Control(payload))
                    .await?;
                Ok(false)
            }
            ControlMsg::Event(StreamEvent::ChildClosed { stream_id, ty }) => {
                // A child VoiceControl stream closed under us — notify the
                // client via control once `OutboundMessage` gains a variant.
                info!(
                    conn = %self.conn,
                    child = %stream_id,
                    ?ty,
                    "child stream closed",
                );
                Ok(false)
            }
            ControlMsg::Event(StreamEvent::Outbound(_)) => Ok(false),
            ControlMsg::Event(StreamEvent::Close) => Ok(true),
        }
    }

    async fn on_error(&mut self, error: Self::Error) -> bool {
        warn!(conn = %self.conn, "control: {error}");
        true
    }

    fn display_name() -> &'static str {
        "ControlHandler"
    }
}
