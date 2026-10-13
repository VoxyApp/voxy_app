//! Привязка `AudioFrame` к универсальной шине `lib_bus`.

use lib_bus::prelude::*;
use lib_thread::Priority;

use super::AudioFrame;

#[derive(Debug, Clone)]
pub enum AudioCtl {
    SetVolume(f32),
    Mute(bool),
    Reset,
}

impl BusKind for AudioFrame {
    const CHANNEL_CAPACITY: usize = 256;
    const COMMAND_CAPACITY: usize = 16;
    const THREAD_PRIORITY: Priority = Priority::Highest;
    type InnerCommand = AudioCtl;
}

pub type AudioBus = Bus<AudioFrame>;
pub type AudioBusHandler = BusHandler<AudioFrame>;
pub type AudioBusSender = BusSender<AudioFrame>;
pub type AudioPublisher = PublisherSender<AudioFrame>;
pub type AudioStream = BusReceiver<AudioFrame>;
