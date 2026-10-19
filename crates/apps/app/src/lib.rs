// region:    --- Modules

// -- Modules
mod config;
mod error;

pub mod audio;
pub mod docked;
pub mod runtime;
pub mod voice_ui;

// -- Flatten
pub use config::service_config;
pub use error::{Error, Result};

// endregion: --- Modules
