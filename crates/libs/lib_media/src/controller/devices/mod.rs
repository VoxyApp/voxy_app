mod audio;

use vibraudio::{DeviceInfo, StreamDirection};

pub use audio::AudioDeviceWatcher;

/// Событие hot-plug устройств.
#[derive(Debug, Clone)]
pub enum DeviceEvent {
    Added(DeviceInfo),
    Removed { id: String },
    DefaultChanged { direction: StreamDirection },
}

/// Селектор устройства.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceSelector {
    Default,
    ById(String),
    ByName(String),
}
