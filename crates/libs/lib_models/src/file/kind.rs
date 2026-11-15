use crate::stream::StreamType;
use lib_protocol::identifiers::StreamId;
use lib_quic::{
    RecvStream, Result, SendStream, Session,
    stream::{Kind, QuicStream, QuicStreamKind, QuicStreamReader, QuicStreamWriter},
};

pub type FileReader = QuicStreamReader<FileKind>;
pub type FileWriter = QuicStreamWriter<FileKind>;
pub type FileStreamsPair = (FileReader, FileWriter);

pub const FILE_MESSAGE_SIZE: usize = 65536;

pub struct FileKind;

impl QuicStreamKind for FileKind {
    const KIND: Kind = StreamType::File.kind();
    const SIZE: usize = FILE_MESSAGE_SIZE;
}

#[allow(async_fn_in_trait)]
pub trait FileStreamExt {
    async fn open_file(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<FileStreamsPair>;
    async fn open_file_uni(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<FileWriter>;
    fn file_from_parts(
        send: SendStream,
        recv: RecvStream,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> FileStreamsPair;
    fn file_from_uni(recv: RecvStream, stream_id: StreamId) -> FileReader;
}

impl FileStreamExt for QuicStream {
    async fn open_file(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<FileStreamsPair> {
        Self::open_bi::<FileKind>(session, stream_id, auto_flush).await
    }
    async fn open_file_uni(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<FileWriter> {
        Self::open_uni::<FileKind>(session, stream_id, auto_flush).await
    }
    fn file_from_parts(
        send: SendStream,
        recv: RecvStream,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> FileStreamsPair {
        Self::from_bi_parts::<FileKind>(send, recv, stream_id, auto_flush)
    }
    fn file_from_uni(recv: RecvStream, stream_id: StreamId) -> FileReader {
        Self::from_uni_recv::<FileKind>(recv, stream_id)
    }
}
