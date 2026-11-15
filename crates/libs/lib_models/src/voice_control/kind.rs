use crate::stream::StreamType;
use lib_protocol::identifiers::StreamId;
use lib_quic::{
    RecvStream, Result, SendStream, Session,
    stream::{Kind, QuicStream, QuicStreamKind, QuicStreamReader, QuicStreamWriter},
};

pub type VoiceControlReader = QuicStreamReader<VoiceControlKind>;
pub type VoiceControlWriter = QuicStreamWriter<VoiceControlKind>;
pub type VoiceControlStreamsPair = (VoiceControlReader, VoiceControlWriter);

pub const VOICE_CONTROL_MESSAGE_SIZE: usize = 1024;

pub struct VoiceControlKind;

impl QuicStreamKind for VoiceControlKind {
    const KIND: Kind = StreamType::VoiceControl.kind();
    const SIZE: usize = VOICE_CONTROL_MESSAGE_SIZE;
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
