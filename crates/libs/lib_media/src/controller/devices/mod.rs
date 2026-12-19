mod audio;

use serde::{Deserialize, Serialize};
use vibraudio::{DeviceInfo, StreamDirection};

pub use audio::AudioDeviceWatcher;

/// Событие hot-plug устройств.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DeviceEvent {
    Added(DeviceInfo),
    Removed { id: String },
    DefaultChanged { direction: StreamDirection },
}

/// Селектор устройства.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceSelector {
    Default,
    ById(String),
    ByName(String),
}
