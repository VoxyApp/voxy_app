use lib_protocol::identifiers::StreamId;
use lib_transport::{
    Result, StreamTransport,
    stream::{Kind, StreamKind, StreamReader, StreamWriter},
};

use crate::stream_type::StreamType;

pub type NotificationReader<T> = StreamReader<NotificationKind, <T as StreamTransport>::Recv>;
pub type NotificationWriter<T> = StreamWriter<NotificationKind, <T as StreamTransport>::Send>;
pub type NotificationStreamsPair<T> = (NotificationReader<T>, NotificationWriter<T>);

pub const NOTIFICATION_MESSAGE_SIZE: usize = 4096;

pub struct NotificationKind;

impl StreamKind for NotificationKind {
    const KIND: Kind = StreamType::Notification.kind();
    const SIZE: usize = NOTIFICATION_MESSAGE_SIZE;
}

#[allow(async_fn_in_trait)]
pub trait NotificationStreamExt: StreamTransport {
    async fn open_notification(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<NotificationStreamsPair<Self>>;
    async fn open_notification_uni(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<NotificationWriter<Self>>;
    fn notification_from_parts(
        send: Self::Send,
        recv: Self::Recv,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> NotificationStreamsPair<Self>;
    fn notification_from_uni(recv: Self::Recv, stream_id: StreamId) -> NotificationReader<Self>;
}

impl<T: StreamTransport> NotificationStreamExt for T {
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
