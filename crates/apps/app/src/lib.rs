// region:    --- Modules

// -- Modules
mod config;
mod error;

pub mod camera_ui;
pub mod components;
pub mod docked;
pub mod media;
#[cfg(not(windows))]
pub mod screen_ui;
pub mod voice_ui;
pub mod voxy_ui;

// -- Flatten
pub use config::service_config;
pub use error::{Error, Result};

// endregion: --- Modules
