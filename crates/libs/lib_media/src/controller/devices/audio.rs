use crate::Result;
use vibraudio::{ChannelProfile, DeviceInfo, StreamDirection};

/// Лёгкая обёртка для опроса устройств и будущих событий hot-plug.
#[derive(Debug, Default)]
pub struct AudioDeviceWatcher;

impl AudioDeviceWatcher {
    pub fn new() -> Self {
        Self
    }

    pub async fn default_input(&self) -> Result<DeviceInfo> {
        Ok(vibraudio::default_device(StreamDirection::Capture).await?)
    }

    pub async fn default_output(&self) -> Result<DeviceInfo> {
        Ok(vibraudio::default_device(StreamDirection::Playback).await?)
    }

    pub async fn input_devices(&self) -> Result<Vec<DeviceInfo>> {
        Ok(vibraudio::list_devices(StreamDirection::Capture).await?)
    }

    pub async fn output_devices(&self) -> Result<Vec<DeviceInfo>> {
        Ok(vibraudio::list_devices(StreamDirection::Playback).await?)
    }
}
