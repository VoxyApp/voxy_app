mod audio;
#[cfg(not(target_arch = "wasm32"))]
mod camera;
mod connection;
mod controller;

#[cfg(target_os = "linux")]
mod screen;

pub use audio::{AudioRig, run_audio};
#[cfg(not(target_arch = "wasm32"))]
pub use camera::{CameraRig, run_camera};
pub use connection::connect;
#[cfg(not(target_arch = "wasm32"))]
pub use controller::VideoStatus;
pub use controller::{AudioStatus, MediaController};
#[cfg(target_os = "linux")]
pub use screen::{ScreenRig, run_screen};
