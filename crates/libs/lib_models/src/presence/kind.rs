use lib_protocol::types::{Kind, StreamKind};

use crate::stream_type::StreamType;

pub const PRESENCE_MESSAGE_SIZE: usize = 4096;

#[derive(Debug)]
pub struct PresenceKind;

impl StreamKind for PresenceKind {
    const KIND: Kind = StreamType::Presence.kind();
    const SIZE: usize = PRESENCE_MESSAGE_SIZE;
}
