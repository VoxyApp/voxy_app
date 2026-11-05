//! Привязка `VideoFrame` к универсальной шине `lib_bus`.

use lib_bus::prelude::*;
use lib_thread::Priority;

use super::VideoFrame;

impl BusKind for VideoFrame {
    const CHANNEL_CAPACITY: usize = 32;
    const COMMAND_CAPACITY: usize = 16;
    const THREAD_PRIORITY: Priority = Priority::Highest;
    type InnerCommand = ();
}

pub type VideoBus = Bus<VideoFrame>;
pub type VideoBusHandler = BusHandler<VideoFrame>;
pub type VideoBusSender = BusSender<VideoFrame>;
pub type VideoPublisher = PublisherSender<VideoFrame>;
pub type VideoStream = BusReceiver<VideoFrame>;
pub type VideoStreamAsync = BusReceiverAsync<VideoFrame>;
