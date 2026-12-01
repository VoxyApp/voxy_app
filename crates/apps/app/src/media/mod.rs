mod audio;
#[cfg(not(target_arch = "wasm32"))]
mod camera;
mod connection;
mod controller;

#[cfg(target_os = "linux")]
mod screen;

pub(crate) use audio::{AudioRig, run_audio};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use camera::{CameraRig, run_camera};
pub(crate) use connection::connect;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use controller::VideoStatus;
pub(crate) use controller::{AudioStatus, MediaController};
#[cfg(target_os = "linux")]
pub(crate) use screen::{ScreenRig, run_screen};
