use lib_protocol::types::{Kind, StreamKind};

use crate::stream_type::StreamType;

pub const NOTIFICATION_MESSAGE_SIZE: usize = 4096;

#[derive(Debug)]
pub struct NotificationKind;

impl StreamKind for NotificationKind {
    const KIND: Kind = StreamType::Notification.kind();
    const SIZE: usize = NOTIFICATION_MESSAGE_SIZE;
}
