//! Domain stream adapters, enabled by the model-streams feature.

use lib_models::chat::ChatKind;
use lib_protocol::identifiers::StreamId;
use lib_transport::{
    Result, StreamTransport,
    stream::{StreamReader, StreamWriter},
};

pub type ChatReader<T> = StreamReader<ChatKind, <T as StreamTransport>::Recv>;
pub type ChatWriter<T> = StreamWriter<ChatKind, <T as StreamTransport>::Send>;
pub type ChatStreamsPair<T> = (ChatReader<T>, ChatWriter<T>);

#[allow(async_fn_in_trait)]
pub trait ChatStreamExt: StreamTransport {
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
impl<T: StreamTransport> ChatStreamExt for T {}
use lib_models::file::FileKind;

pub type FileReader<T> = StreamReader<FileKind, <T as StreamTransport>::Recv>;
pub type FileWriter<T> = StreamWriter<FileKind, <T as StreamTransport>::Send>;
pub type FileStreamsPair<T> = (FileReader<T>, FileWriter<T>);

#[allow(async_fn_in_trait)]
pub trait FileStreamExt: StreamTransport {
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
impl<T: StreamTransport> FileStreamExt for T {}
use lib_models::notification::NotificationKind;

pub type NotificationReader<T> = StreamReader<NotificationKind, <T as StreamTransport>::Recv>;
pub type NotificationWriter<T> = StreamWriter<NotificationKind, <T as StreamTransport>::Send>;
pub type NotificationStreamsPair<T> = (NotificationReader<T>, NotificationWriter<T>);

#[allow(async_fn_in_trait)]
pub trait NotificationStreamExt: StreamTransport {
    async fn open_notification(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<NotificationStreamsPair<Self>> {
        self.open_bi::<NotificationKind>(stream_id, auto_flush)
            .await
    }
    async fn open_notification_uni(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<NotificationWriter<Self>> {
        self.open_uni::<NotificationKind>(stream_id, auto_flush)
            .await
    }
    fn notification_from_parts(
        send: Self::Send,
        recv: Self::Recv,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> NotificationStreamsPair<Self> {
        (
            StreamReader::new(stream_id, recv),
            StreamWriter::new(stream_id, send, auto_flush),
        )
    }
    fn notification_from_uni(recv: Self::Recv, stream_id: StreamId) -> NotificationReader<Self> {
        StreamReader::new(stream_id, recv)
    }
}
impl<T: StreamTransport> NotificationStreamExt for T {}
use lib_models::presence::PresenceKind;

pub type PresenceReader<T> = StreamReader<PresenceKind, <T as StreamTransport>::Recv>;
pub type PresenceWriter<T> = StreamWriter<PresenceKind, <T as StreamTransport>::Send>;
pub type PresenceStreamsPair<T> = (PresenceReader<T>, PresenceWriter<T>);

#[allow(async_fn_in_trait)]
pub trait PresenceStreamExt: StreamTransport {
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
impl<T: StreamTransport> PresenceStreamExt for T {}
use lib_models::voice_control::VoiceControlKind;

pub type VoiceControlReader<T> = StreamReader<VoiceControlKind, <T as StreamTransport>::Recv>;
pub type VoiceControlWriter<T> = StreamWriter<VoiceControlKind, <T as StreamTransport>::Send>;
pub type VoiceControlStreamsPair<T> = (VoiceControlReader<T>, VoiceControlWriter<T>);

#[allow(async_fn_in_trait)]
pub trait VoiceControlStreamExt: StreamTransport {
    async fn open_voice_control(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<VoiceControlStreamsPair<Self>> {
        self.open_bi::<VoiceControlKind>(stream_id, auto_flush)
            .await
    }
    async fn open_voice_control_uni(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<VoiceControlWriter<Self>> {
        self.open_uni::<VoiceControlKind>(stream_id, auto_flush)
            .await
    }
    fn voice_control_from_parts(
        send: Self::Send,
        recv: Self::Recv,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> VoiceControlStreamsPair<Self> {
        (
            StreamReader::new(stream_id, recv),
            StreamWriter::new(stream_id, send, auto_flush),
        )
    }
    fn voice_control_from_uni(recv: Self::Recv, stream_id: StreamId) -> VoiceControlReader<Self> {
        StreamReader::new(stream_id, recv)
    }
}
impl<T: StreamTransport> VoiceControlStreamExt for T {}
