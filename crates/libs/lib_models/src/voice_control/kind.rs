use lib_protocol::types::{Kind, StreamKind};

use crate::stream_type::StreamType;

pub const VOICE_CONTROL_MESSAGE_SIZE: usize = 1024;

#[derive(Debug)]
pub struct VoiceControlKind;

impl StreamKind for VoiceControlKind {
    const KIND: Kind = StreamType::VoiceControl.kind();
    const SIZE: usize = VOICE_CONTROL_MESSAGE_SIZE;
}
