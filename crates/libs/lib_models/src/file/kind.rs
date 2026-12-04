use lib_protocol::types::{Kind, StreamKind};

use crate::stream_type::StreamType;

pub const FILE_MESSAGE_SIZE: usize = 65536;

#[derive(Debug)]
pub struct FileKind;

impl StreamKind for FileKind {
    const KIND: Kind = StreamType::File.kind();
    const SIZE: usize = FILE_MESSAGE_SIZE;
}
