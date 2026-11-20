use lib_protocol::identifiers::StreamId;
use lib_transport::{
    Result, StreamTransport,
    stream::{Kind, StreamKind, StreamReader, StreamWriter},
};

use crate::stream_type::StreamType;

pub type FileReader<T> = StreamReader<FileKind, <T as StreamTransport>::Recv>;
pub type FileWriter<T> = StreamWriter<FileKind, <T as StreamTransport>::Send>;
pub type FileStreamsPair<T> = (FileReader<T>, FileWriter<T>);

pub const FILE_MESSAGE_SIZE: usize = 65536;

pub struct FileKind;

impl StreamKind for FileKind {
    const KIND: Kind = StreamType::File.kind();
    const SIZE: usize = FILE_MESSAGE_SIZE;
}

#[allow(async_fn_in_trait)]
pub trait FileStreamExt: StreamTransport {
    async fn open_file(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<FileStreamsPair<Self>>;
    async fn open_file_uni(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<FileWriter<Self>>;
    fn file_from_parts(
        send: Self::Send,
        recv: Self::Recv,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> FileStreamsPair<Self>;
    fn file_from_uni(recv: Self::Recv, stream_id: StreamId) -> FileReader<Self>;
}

impl<T: StreamTransport> FileStreamExt for T {
    async fn open_file(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<FileStreamsPair<Self>> {
        self.open_bi::<FileKind>(stream_id, auto_flush).await
    }

    async fn open_file_uni(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<FileWriter<Self>> {
        self.open_uni::<FileKind>(stream_id, auto_flush).await
    }

    fn file_from_parts(
        send: Self::Send,
        recv: Self::Recv,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> FileStreamsPair<Self> {
        (
            StreamReader::new(stream_id, recv),
            StreamWriter::new(stream_id, send, auto_flush),
        )
    }

    fn file_from_uni(recv: Self::Recv, stream_id: StreamId) -> FileReader<Self> {
        StreamReader::new(stream_id, recv)
    }
}
