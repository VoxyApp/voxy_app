use lib_protocol::identifiers::StreamId;
use lib_transport::{
    Result, StreamTransport,
    stream::{Kind, StreamKind, StreamReader, StreamWriter},
};

use crate::stream_type::StreamType;

pub type VoiceControlReader<T> = StreamReader<VoiceControlKind, <T as StreamTransport>::Recv>;
pub type VoiceControlWriter<T> = StreamWriter<VoiceControlKind, <T as StreamTransport>::Send>;
pub type VoiceControlStreamsPair<T> = (VoiceControlReader<T>, VoiceControlWriter<T>);

pub const VOICE_CONTROL_MESSAGE_SIZE: usize = 1024;

pub struct VoiceControlKind;

impl StreamKind for VoiceControlKind {
    const KIND: Kind = StreamType::VoiceControl.kind();
    const SIZE: usize = VOICE_CONTROL_MESSAGE_SIZE;
}

#[allow(async_fn_in_trait)]
pub trait VoiceControlStreamExt: StreamTransport {
    async fn open_voice_control(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<VoiceControlStreamsPair<Self>>;
    async fn open_voice_control_uni(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<VoiceControlWriter<Self>>;
    fn voice_control_from_parts(
        send: Self::Send,
        recv: Self::Recv,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> VoiceControlStreamsPair<Self>;
    fn voice_control_from_uni(recv: Self::Recv, stream_id: StreamId) -> VoiceControlReader<Self>;
}

impl<T: StreamTransport> VoiceControlStreamExt for T {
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
