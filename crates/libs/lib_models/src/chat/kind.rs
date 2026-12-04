use lib_protocol::types::{Kind, StreamKind};

use crate::stream_type::StreamType;

pub const CHAT_MESSAGE_SIZE: usize = 8192;

#[derive(Debug)]
pub struct ChatKind;

impl StreamKind for ChatKind {
    const KIND: Kind = StreamType::Chat.kind();
    const SIZE: usize = CHAT_MESSAGE_SIZE;
}
