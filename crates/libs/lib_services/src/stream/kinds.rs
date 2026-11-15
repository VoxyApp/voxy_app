//! Concrete QUIC stream kinds.
//!
//! Every `Kind` binds a wire discriminant (`KIND: Kind`) and a maximum payload
//! size (`SIZE: usize`). Services reference these kinds when opening or
//! accepting streams; `lib_quic` itself has no concrete kinds.
//!
//! `KIND` for each concrete type is derived from [`StreamType`] via
//! `StreamType::X.kind()`, so the wire discriminant lives in one place —
//! `StreamType` — and cannot drift from the `Prefix` byte.
//!
//! `*StreamExt` traits add kind-specific convenience methods on top of
//! `lib_quic::stream::QuicStream` (the base API is `open_bi::<K>` /
//! `from_bi_parts::<K>` — traits only shorten call sites).

use crate::stream::StreamType;
use lib_protocol::identifiers::StreamId;
use lib_quic::stream::{Kind, QuicStream, QuicStreamKind, QuicStreamReader, QuicStreamWriter};
use lib_quic::{RecvStream, Result, SendStream, Session};

// ============================================================================
// Max message sizes (bytes of payload per message)
// ============================================================================

pub const CONTROL_MESSAGE_SIZE: usize = 4096;
pub const CHAT_MESSAGE_SIZE: usize = 8192;
pub const FILE_MESSAGE_SIZE: usize = 65536;
pub const NOTIFICATION_MESSAGE_SIZE: usize = 4096;
pub const PRESENCE_MESSAGE_SIZE: usize = 4096;
pub const VOICE_CONTROL_MESSAGE_SIZE: usize = 1024;

// ============================================================================
// Kind marker types
// ============================================================================

pub struct ControlKind;
pub struct ChatKind;
pub struct FileKind;
pub struct NotificationKind;
pub struct PresenceKind;
pub struct VoiceControlKind;

impl QuicStreamKind for ControlKind {
    const KIND: Kind = StreamType::Control.kind();
    const SIZE: usize = CONTROL_MESSAGE_SIZE;
}
impl QuicStreamKind for ChatKind {
    const KIND: Kind = StreamType::Chat.kind();
    const SIZE: usize = CHAT_MESSAGE_SIZE;
}
impl QuicStreamKind for FileKind {
    const KIND: Kind = StreamType::File.kind();
    const SIZE: usize = FILE_MESSAGE_SIZE;
}
impl QuicStreamKind for NotificationKind {
    const KIND: Kind = StreamType::Notification.kind();
    const SIZE: usize = NOTIFICATION_MESSAGE_SIZE;
}
impl QuicStreamKind for PresenceKind {
    const KIND: Kind = StreamType::Presence.kind();
    const SIZE: usize = PRESENCE_MESSAGE_SIZE;
}
impl QuicStreamKind for VoiceControlKind {
    const KIND: Kind = StreamType::VoiceControl.kind();
    const SIZE: usize = VOICE_CONTROL_MESSAGE_SIZE;
}

// ============================================================================
// Type aliases
// ============================================================================

pub type ControlReader = QuicStreamReader<ControlKind>;
pub type ControlWriter = QuicStreamWriter<ControlKind>;
pub type ControlStreamsPair = (ControlReader, ControlWriter);

pub type ChatReader = QuicStreamReader<ChatKind>;
pub type ChatWriter = QuicStreamWriter<ChatKind>;
pub type ChatStreamsPair = (ChatReader, ChatWriter);

pub type FileReader = QuicStreamReader<FileKind>;
pub type FileWriter = QuicStreamWriter<FileKind>;
pub type FileStreamsPair = (FileReader, FileWriter);

pub type NotificationReader = QuicStreamReader<NotificationKind>;
pub type NotificationWriter = QuicStreamWriter<NotificationKind>;
pub type NotificationStreamsPair = (NotificationReader, NotificationWriter);

pub type PresenceReader = QuicStreamReader<PresenceKind>;
pub type PresenceWriter = QuicStreamWriter<PresenceKind>;
pub type PresenceStreamsPair = (PresenceReader, PresenceWriter);

pub type VoiceControlReader = QuicStreamReader<VoiceControlKind>;
pub type VoiceControlWriter = QuicStreamWriter<VoiceControlKind>;
pub type VoiceControlStreamsPair = (VoiceControlReader, VoiceControlWriter);

// ============================================================================
// Convenience extension traits
// ============================================================================
//
// `impl QuicStream { pub fn open_control(...) }` is impossible outside
// `lib_quic` (orphan rule). Traits keep the call site short:
//
//     use lib_services::gateway::ControlStreamExt;
//     QuicStream::open_control(&session, id, true).await?;
//
// The base `QuicStream::open_bi::<ControlKind>(...)` still works without the
// trait in scope.

#[allow(async_fn_in_trait)]
pub trait ControlStreamExt {
    async fn open_control(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<ControlStreamsPair>;
    async fn open_control_uni(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<ControlWriter>;
    fn control_from_parts(
        send: SendStream,
        recv: RecvStream,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> ControlStreamsPair;
    fn control_from_uni(recv: RecvStream, stream_id: StreamId) -> ControlReader;
}

impl ControlStreamExt for QuicStream {
    async fn open_control(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<ControlStreamsPair> {
        Self::open_bi::<ControlKind>(session, stream_id, auto_flush).await
    }
    async fn open_control_uni(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<ControlWriter> {
        Self::open_uni::<ControlKind>(session, stream_id, auto_flush).await
    }
    fn control_from_parts(
        send: SendStream,
        recv: RecvStream,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> ControlStreamsPair {
        Self::from_bi_parts::<ControlKind>(send, recv, stream_id, auto_flush)
    }
    fn control_from_uni(recv: RecvStream, stream_id: StreamId) -> ControlReader {
        Self::from_uni_recv::<ControlKind>(recv, stream_id)
    }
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

#[allow(async_fn_in_trait)]
pub trait VoiceControlStreamExt {
    async fn open_voice_control(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<VoiceControlStreamsPair>;
    async fn open_voice_control_uni(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<VoiceControlWriter>;
    fn voice_control_from_parts(
        send: SendStream,
        recv: RecvStream,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> VoiceControlStreamsPair;
    fn voice_control_from_uni(recv: RecvStream, stream_id: StreamId) -> VoiceControlReader;
}

impl VoiceControlStreamExt for QuicStream {
    async fn open_voice_control(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<VoiceControlStreamsPair> {
        Self::open_bi::<VoiceControlKind>(session, stream_id, auto_flush).await
    }
    async fn open_voice_control_uni(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<VoiceControlWriter> {
        Self::open_uni::<VoiceControlKind>(session, stream_id, auto_flush).await
    }
    fn voice_control_from_parts(
        send: SendStream,
        recv: RecvStream,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> VoiceControlStreamsPair {
        Self::from_bi_parts::<VoiceControlKind>(send, recv, stream_id, auto_flush)
    }
    fn voice_control_from_uni(recv: RecvStream, stream_id: StreamId) -> VoiceControlReader {
        Self::from_uni_recv::<VoiceControlKind>(recv, stream_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_quic::stream::{Kind, QuicStreamKind};

    #[test]
    fn kind_matches_stream_type() {
        assert_eq!(ControlKind::KIND, StreamType::Control.kind());
        assert_eq!(ChatKind::KIND, StreamType::Chat.kind());
        assert_eq!(FileKind::KIND, StreamType::File.kind());
        assert_eq!(NotificationKind::KIND, StreamType::Notification.kind());
        assert_eq!(PresenceKind::KIND, StreamType::Presence.kind());
        assert_eq!(VoiceControlKind::KIND, StreamType::VoiceControl.kind());
    }

    #[test]
    fn size_matches_constants() {
        assert_eq!(ControlKind::SIZE, CONTROL_MESSAGE_SIZE);
        assert_eq!(ChatKind::SIZE, CHAT_MESSAGE_SIZE);
        assert_eq!(FileKind::SIZE, FILE_MESSAGE_SIZE);
        assert_eq!(NotificationKind::SIZE, NOTIFICATION_MESSAGE_SIZE);
        assert_eq!(PresenceKind::SIZE, PRESENCE_MESSAGE_SIZE);
        assert_eq!(VoiceControlKind::SIZE, VOICE_CONTROL_MESSAGE_SIZE);
    }

    #[test]
    fn kinds_are_distinct() {
        let kinds: [Kind; 6] = [
            ControlKind::KIND,
            ChatKind::KIND,
            FileKind::KIND,
            NotificationKind::KIND,
            PresenceKind::KIND,
            VoiceControlKind::KIND,
        ];
        let unique: std::collections::HashSet<_> = kinds.iter().collect();
        assert_eq!(unique.len(), 6, "duplicate KIND discriminant");
    }

    #[test]
    fn roundtrip_via_stream_type() {
        // kind → StreamType → kind must be identity
        for (kind, ty) in [
            (ControlKind::KIND, StreamType::Control),
            (ChatKind::KIND, StreamType::Chat),
            (FileKind::KIND, StreamType::File),
            (NotificationKind::KIND, StreamType::Notification),
            (PresenceKind::KIND, StreamType::Presence),
            (VoiceControlKind::KIND, StreamType::VoiceControl),
        ] {
            assert_eq!(StreamType::from_kind(kind).unwrap(), ty);
            assert_eq!(ty.kind(), kind);
        }
    }
}
