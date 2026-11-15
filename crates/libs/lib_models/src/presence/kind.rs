use crate::stream::StreamType;
use lib_protocol::identifiers::StreamId;
use lib_quic::{
    RecvStream, Result, SendStream, Session,
    stream::{Kind, QuicStream, QuicStreamKind, QuicStreamReader, QuicStreamWriter},
};

pub type PresenceReader = QuicStreamReader<PresenceKind>;
pub type PresenceWriter = QuicStreamWriter<PresenceKind>;
pub type PresenceStreamsPair = (PresenceReader, PresenceWriter);

pub const PRESENCE_MESSAGE_SIZE: usize = 4096;

pub struct PresenceKind;

impl QuicStreamKind for PresenceKind {
    const KIND: Kind = StreamType::Presence.kind();
    const SIZE: usize = PRESENCE_MESSAGE_SIZE;
}

#[allow(async_fn_in_trait)]
pub trait PresenceStreamExt {
    async fn open_presence(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<PresenceStreamsPair>;
    async fn open_presence_uni(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<PresenceWriter>;
    fn presence_from_parts(
        send: SendStream,
        recv: RecvStream,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> PresenceStreamsPair;
    fn presence_from_uni(recv: RecvStream, stream_id: StreamId) -> PresenceReader;
}

impl PresenceStreamExt for QuicStream {
    async fn open_presence(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<PresenceStreamsPair> {
        Self::open_bi::<PresenceKind>(session, stream_id, auto_flush).await
    }
    async fn open_presence_uni(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<PresenceWriter> {
        Self::open_uni::<PresenceKind>(session, stream_id, auto_flush).await
    }
    fn presence_from_parts(
        send: SendStream,
        recv: RecvStream,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> PresenceStreamsPair {
        Self::from_bi_parts::<PresenceKind>(send, recv, stream_id, auto_flush)
    }
    fn presence_from_uni(recv: RecvStream, stream_id: StreamId) -> PresenceReader {
        Self::from_uni_recv::<PresenceKind>(recv, stream_id)
    }
}
