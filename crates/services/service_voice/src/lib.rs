// region:    --- Modules

// -- Modules
mod config;
mod error;

pub mod app;
pub mod consts;
pub mod init;

// -- Flatten
pub use config::service_config;
pub use error::{Error, Result};

// endregion: --- Modules
