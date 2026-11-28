// region:    --- Modules

// -- Modules
mod config;
mod error;

pub mod media;
pub mod voxy_ui;

// -- Flatten
pub use config::service_config;
pub use error::{Error, Result};

// endregion: --- Modules
