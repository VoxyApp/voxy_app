use lib_protocol::identifiers::StreamId;
use lib_transport::{
    Result, StreamTransport,
    stream::{Kind, StreamKind, StreamReader, StreamWriter},
};

use crate::stream_type::StreamType;

pub type PresenceReader<T> = StreamReader<PresenceKind, <T as StreamTransport>::Recv>;
pub type PresenceWriter<T> = StreamWriter<PresenceKind, <T as StreamTransport>::Send>;
pub type PresenceStreamsPair<T> = (PresenceReader<T>, PresenceWriter<T>);

pub const PRESENCE_MESSAGE_SIZE: usize = 4096;

pub struct PresenceKind;

impl StreamKind for PresenceKind {
    const KIND: Kind = StreamType::Presence.kind();
    const SIZE: usize = PRESENCE_MESSAGE_SIZE;
}

#[allow(async_fn_in_trait)]
pub trait PresenceStreamExt: StreamTransport {
    async fn open_presence(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<PresenceStreamsPair<Self>>;
    async fn open_presence_uni(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<PresenceWriter<Self>>;
    fn presence_from_parts(
        send: Self::Send,
        recv: Self::Recv,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> PresenceStreamsPair<Self>;
    fn presence_from_uni(recv: Self::Recv, stream_id: StreamId) -> PresenceReader<Self>;
}

impl<T: StreamTransport> PresenceStreamExt for T {
    async fn open_presence(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<PresenceStreamsPair<Self>> {
        self.open_bi::<PresenceKind>(stream_id, auto_flush).await
    }

    async fn open_presence_uni(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<PresenceWriter<Self>> {
        self.open_uni::<PresenceKind>(stream_id, auto_flush).await
    }

    fn presence_from_parts(
        send: Self::Send,
        recv: Self::Recv,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> PresenceStreamsPair<Self> {
        (
            StreamReader::new(stream_id, recv),
            StreamWriter::new(stream_id, send, auto_flush),
        )
    }

    fn presence_from_uni(recv: Self::Recv, stream_id: StreamId) -> PresenceReader<Self> {
        StreamReader::new(stream_id, recv)
    }
}
