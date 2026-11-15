use crate::stream::StreamType;
use lib_protocol::identifiers::StreamId;
use lib_quic::{
    RecvStream, Result, SendStream, Session,
    stream::{Kind, QuicStream, QuicStreamKind, QuicStreamReader, QuicStreamWriter},
};

pub type NotificationReader = QuicStreamReader<NotificationKind>;
pub type NotificationWriter = QuicStreamWriter<NotificationKind>;
pub type NotificationStreamsPair = (NotificationReader, NotificationWriter);

pub const NOTIFICATION_MESSAGE_SIZE: usize = 4096;

pub struct NotificationKind;

impl QuicStreamKind for NotificationKind {
    const KIND: Kind = StreamType::Notification.kind();
    const SIZE: usize = NOTIFICATION_MESSAGE_SIZE;
}

#[allow(async_fn_in_trait)]
pub trait NotificationStreamExt {
    async fn open_notification(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<NotificationStreamsPair>;
    async fn open_notification_uni(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<NotificationWriter>;
    fn notification_from_parts(
        send: SendStream,
        recv: RecvStream,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> NotificationStreamsPair;
    fn notification_from_uni(recv: RecvStream, stream_id: StreamId) -> NotificationReader;
}

impl NotificationStreamExt for QuicStream {
    async fn open_notification(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<NotificationStreamsPair> {
        Self::open_bi::<NotificationKind>(session, stream_id, auto_flush).await
    }
    async fn open_notification_uni(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<NotificationWriter> {
        Self::open_uni::<NotificationKind>(session, stream_id, auto_flush).await
    }
    fn notification_from_parts(
        send: SendStream,
        recv: RecvStream,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> NotificationStreamsPair {
        Self::from_bi_parts::<NotificationKind>(send, recv, stream_id, auto_flush)
    }
    fn notification_from_uni(recv: RecvStream, stream_id: StreamId) -> NotificationReader {
        Self::from_uni_recv::<NotificationKind>(recv, stream_id)
    }
}
