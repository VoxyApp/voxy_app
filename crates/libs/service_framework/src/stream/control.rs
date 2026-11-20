use std::marker::PhantomData;

use lib_protocol::Envelope;
use lib_protocol::handler::Handler;
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::StateReader;
use lib_transport::Result as QuicResult;
use lib_transport::StreamTransport;
use lib_transport::stream::{Kind, StreamKind, StreamReader, StreamWriter};
use tracing::{debug, error, warn};

use crate::channel::StreamEventRx;
use crate::client::OrchestratorClient;
use crate::error::{Error, Result};
use crate::event::{InboundMessage, OutboundMessage, StreamEvent};
use crate::role::ServiceRole;
use crate::stream::CONTROL_KIND;

pub struct ControlKind;
impl StreamKind for ControlKind {
    const KIND: Kind = CONTROL_KIND;
    const SIZE: usize = 4096;
}

pub type ControlReader<T> = StreamReader<ControlKind, <T as StreamTransport>::Recv>;
pub type ControlWriter<T> = StreamWriter<ControlKind, <T as StreamTransport>::Send>;
pub type ControlStreamsPair<T> = (ControlReader<T>, ControlWriter<T>);

#[allow(async_fn_in_trait)]
pub trait ControlStreamExt: StreamTransport {
    /// Собирает typed-пару из уже принятых частей стрима (после raw-accept).
    fn control_from_parts(
        send: Self::Send,
        recv: Self::Recv,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> ControlStreamsPair<Self> {
        (
            StreamReader::<ControlKind, _>::new(stream_id, recv),
            StreamWriter::<ControlKind, _>::new(stream_id, send, auto_flush),
        )
    }

    /// Открывает control-стрим к пиру.
    async fn open_control(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> QuicResult<ControlStreamsPair<Self>> {
        self.open_bi::<ControlKind>(stream_id, auto_flush).await
    }
}

impl<T: StreamTransport> ControlStreamExt for T {}

pub enum ControlMsg<S: ServiceRole> {
    Inbound(S::ControlIn),
    Event(StreamEvent<S>),
}

/// Framework-owned handler for the master (control) stream. Parses wire
/// bytes through `reader.receive_message()`, forwards decoded commands to
/// the orchestrator, and writes `S::ControlOut` back through
/// `writer.send_message(&Envelope::new(event))`. `ChildClosed` events are
/// routed here by `Connection` so the master can observe its children.
pub struct ControlHandler<T, S>
where
    T: StreamTransport + 'static,
    S: ServiceRole + 'static,
{
    conn: ConnectionId,
    stream_id: StreamId,
    orchestrator: OrchestratorClient<S>,
    events: StreamEventRx<S>,
    reader: ControlReader<T>,
    writer: ControlWriter<T>,
    state: StateReader<S::State>,
    // fn() -> S — Send + Sync независимо от S, поэтому роль не обязана быть
    // Send (PhantomData<S> тянул бы Send от роли в tokio::spawn).
    _role: PhantomData<fn() -> S>,
}

impl<T: StreamTransport + 'static, S: ServiceRole + 'static> ControlHandler<T, S> {
    pub fn new(
        conn: ConnectionId,
        stream_id: StreamId,
        orchestrator: OrchestratorClient<S>,
        events: StreamEventRx<S>,
        reader: ControlReader<T>,
        writer: ControlWriter<T>,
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

impl<T: StreamTransport + 'static, S: ServiceRole + 'static> Handler for ControlHandler<T, S> {
    type Error = Error;
    type Message = ControlMsg<S>;

    async fn receive(&mut self) -> Result<Option<ControlMsg<S>>> {
        let Self { events, reader, .. } = self;
        tokio::select! {
            msg = reader.receive_message() => match msg {
                Ok(Some(m)) => Ok(Some(ControlMsg::Inbound(m.envelope.payload))),
                Ok(None) | Err(lib_transport::Error::Eof) => {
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
