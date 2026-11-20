use std::marker::PhantomData;

use lib_protocol::Envelope;
use lib_protocol::handler::Handler;
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::StateReader;
use lib_quic::Result as QuicResult;
use lib_quic::stream::{Kind, QuicStream, QuicStreamKind, QuicStreamReader, QuicStreamWriter};
use tracing::{debug, error, warn};

use crate::channel::StreamEventRx;
use crate::client::OrchestratorClient;
use crate::error::{Error, Result};
use crate::event::{InboundMessage, OutboundMessage, StreamEvent};
use crate::role::ServiceRole;
use crate::stream::CONTROL_KIND;

pub struct ControlKind;
impl QuicStreamKind for ControlKind {
    const KIND: Kind = CONTROL_KIND;
    const SIZE: usize = 4096;
}

pub type ControlReader = QuicStreamReader<ControlKind>;
pub type ControlWriter = QuicStreamWriter<ControlKind>;
pub type ControlStreamsPair = (ControlReader, ControlWriter);

pub trait ControlStreamExt {
    fn open_control(
        session: &lib_quic::Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> impl std::future::Future<Output = QuicResult<ControlStreamsPair>> + Send;
    fn control_from_parts(
        send: lib_quic::SendStream,
        recv: lib_quic::RecvStream,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> ControlStreamsPair;
}

impl ControlStreamExt for QuicStream {
    async fn open_control(
        session: &lib_quic::Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> QuicResult<ControlStreamsPair> {
        QuicStream::open_bi::<ControlKind>(session, stream_id, auto_flush).await
    }
    fn control_from_parts(
        send: lib_quic::SendStream,
        recv: lib_quic::RecvStream,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> ControlStreamsPair {
        QuicStream::from_bi_parts::<ControlKind>(send, recv, stream_id, auto_flush)
    }
}

pub enum ControlMsg<S: ServiceRole> {
    Inbound(S::ControlIn),
    Event(StreamEvent<S>),
}

/// Framework-owned handler for the master (control) stream. Parses wire
/// bytes through `reader.receive_message::<S::ControlIn>()`, forwards
/// decoded commands to the orchestrator, and writes `S::ControlOut` back
/// through `writer.send_message(&Envelope::new(event))`. `ChildClosed`
/// events are routed here by `Connection` so the master can observe its
/// children.
pub struct ControlHandler<S: ServiceRole> {
    conn: ConnectionId,
    stream_id: StreamId,
    orchestrator: OrchestratorClient<S>,
    events: StreamEventRx<S>,
    reader: ControlReader,
    writer: ControlWriter,
    state: StateReader<S::State>,
    _role: PhantomData<S>,
}

impl<S: ServiceRole> ControlHandler<S> {
    pub fn new(
        conn: ConnectionId,
        stream_id: StreamId,
        orchestrator: OrchestratorClient<S>,
        events: StreamEventRx<S>,
        reader: ControlReader,
        writer: ControlWriter,
        state: StateReader<S::State>,
    ) -> Self {
        Self {
            conn,
            stream_id,
            orchestrator,
            events,
            reader,
            writer,
            state,
            _role: PhantomData,
        }
    }
}

impl<S: ServiceRole> Handler for ControlHandler<S> {
    type Error = Error;
    type Message = ControlMsg<S>;

    async fn receive(&mut self) -> Result<Option<ControlMsg<S>>> {
        let Self { events, reader, .. } = self;
        tokio::select! {
            msg = reader.receive_message::<S::ControlIn>() => match msg {
                Ok(Some(m)) => Ok(Some(ControlMsg::Inbound(m.envelope.payload))),
                Ok(None) | Err(lib_quic::Error::Eof) => {
                    debug!(conn = %self.conn, "control closed by peer");
                    Ok(None)
                }
                Err(e) => {
                    error!(conn = %self.conn, "control read: {e}");
                    Ok(None)
                }
            },
            ev = events.recv() => match ev {
                Ok(e) => Ok(Some(ControlMsg::Event(e))),
                Err(_) => Ok(None),
            }
        }
    }

    #[tracing::instrument(
        skip_all,
        fields(
            conn = %self.conn,
            stream_id = %self.stream_id,
            msg = ?std::mem::discriminant(&msg),
        ),
    )]
    async fn handle(&mut self, msg: ControlMsg<S>) -> Result<bool> {
        match msg {
            ControlMsg::Inbound(cmd) => {
                self.orchestrator
                    .inbound(self.conn, InboundMessage::Control(cmd))
                    .await?;
                Ok(false)
            }
            ControlMsg::Event(StreamEvent::Outbound(OutboundMessage::Control(event))) => {
                let envelope = Envelope::new(event);
                if let Err(e) = self.writer.send_message(&envelope).await {
                    warn!(conn = %self.conn, "control write: {e}");
                }
                Ok(false)
            }
            ControlMsg::Event(StreamEvent::Outbound(OutboundMessage::Stream(_))) => {
                // Dispatch bug: Stream outbound should never reach control.
                warn!(
                    conn = %self.conn,
                    stream_id = %self.stream_id,
                    "control stream received Stream outbound — dispatch bug",
                );
                Ok(false)
            }
            ControlMsg::Event(StreamEvent::ChildClosed { stream_id, kind }) => {
                debug!(conn = %self.conn, child = %stream_id, ?kind, "child closed");
                Ok(false)
            }
            ControlMsg::Event(StreamEvent::Close) => Ok(true),
        }
    }

    fn display_name() -> &'static str {
        "ControlHandler"
    }
    async fn on_error(&mut self, error: Self::Error) -> bool {
        warn!(conn = %self.conn, "control: {error}");
        true
    }
}
