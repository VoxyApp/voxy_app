use lib_protocol::identifiers::StreamId;
use lib_transport::{
    Result, StreamTransport,
    stream::{Kind, StreamKind, StreamReader, StreamWriter},
};

use crate::stream_type::StreamType;

/// Типизированные chat-стримы над любым `StreamTransport`.
///
/// `ChatReader`/`ChatWriter` параметризованы транспортом: их send/recv
/// половины — ассоциированные типы конкретного бэкенда.
pub type ChatReader<T> = StreamReader<ChatKind, <T as StreamTransport>::Recv>;
pub type ChatWriter<T> = StreamWriter<ChatKind, <T as StreamTransport>::Send>;
pub type ChatStreamsPair<T> = (ChatReader<T>, ChatWriter<T>);

pub const CHAT_MESSAGE_SIZE: usize = 8192;

pub struct ChatKind;

impl StreamKind for ChatKind {
    const KIND: Kind = StreamType::Chat.kind();
    const SIZE: usize = CHAT_MESSAGE_SIZE;
}

#[allow(async_fn_in_trait)]
pub trait ChatStreamExt: StreamTransport {
    async fn open_chat(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<ChatStreamsPair<Self>>;
    async fn open_chat_uni(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<ChatWriter<Self>>;
    fn chat_from_parts(
        send: Self::Send,
        recv: Self::Recv,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> ChatStreamsPair<Self>;
    fn chat_from_uni(recv: Self::Recv, stream_id: StreamId) -> ChatReader<Self>;
}

/// Blanket-impl: трейт есть у любого транспорта, отдельная реализация для
/// QUIC не нужна — он сводится к typed-слою ядра.
impl<T: StreamTransport> ChatStreamExt for T {
    async fn open_chat(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<ChatStreamsPair<Self>> {
        self.open_bi::<ChatKind>(stream_id, auto_flush).await
    }

    async fn open_chat_uni(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<ChatWriter<Self>> {
        self.open_uni::<ChatKind>(stream_id, auto_flush).await
    }

    fn chat_from_parts(
        send: Self::Send,
        recv: Self::Recv,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> ChatStreamsPair<Self> {
        (
            StreamReader::new(stream_id, recv),
            StreamWriter::new(stream_id, send, auto_flush),
        )
    }

    fn chat_from_uni(recv: Self::Recv, stream_id: StreamId) -> ChatReader<Self> {
        StreamReader::new(stream_id, recv)
    }
}
