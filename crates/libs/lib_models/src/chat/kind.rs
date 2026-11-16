use lib_protocol::identifiers::StreamId;
use lib_quic::{
    RecvStream, Result, SendStream, Session,
    stream::{Kind, QuicStream, QuicStreamKind, QuicStreamReader, QuicStreamWriter},
};

use crate::stream_type::StreamType;

pub type ChatReader = QuicStreamReader<ChatKind>;
pub type ChatWriter = QuicStreamWriter<ChatKind>;
pub type ChatStreamsPair = (ChatReader, ChatWriter);

pub const CHAT_MESSAGE_SIZE: usize = 8192;

pub struct ChatKind;

impl QuicStreamKind for ChatKind {
    const KIND: Kind = StreamType::Chat.kind();
    const SIZE: usize = CHAT_MESSAGE_SIZE;
}

#[allow(async_fn_in_trait)]
pub trait ChatStreamExt {
    async fn open_chat(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<ChatStreamsPair>;
    async fn open_chat_uni(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<ChatWriter>;
    fn chat_from_parts(
        send: SendStream,
        recv: RecvStream,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> ChatStreamsPair;
    fn chat_from_uni(recv: RecvStream, stream_id: StreamId) -> ChatReader;
}

impl ChatStreamExt for QuicStream {
    async fn open_chat(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<ChatStreamsPair> {
        Self::open_bi::<ChatKind>(session, stream_id, auto_flush).await
    }
    async fn open_chat_uni(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<ChatWriter> {
        Self::open_uni::<ChatKind>(session, stream_id, auto_flush).await
    }
    fn chat_from_parts(
        send: SendStream,
        recv: RecvStream,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> ChatStreamsPair {
        Self::from_bi_parts::<ChatKind>(send, recv, stream_id, auto_flush)
    }
    fn chat_from_uni(recv: RecvStream, stream_id: StreamId) -> ChatReader {
        Self::from_uni_recv::<ChatKind>(recv, stream_id)
    }
}
