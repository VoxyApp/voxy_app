// region:    --- Modules

// -- Modules
pub mod consts;
pub mod init;

mod config;
mod db;
mod error;

// -- Flatten
pub use config::service_config;
pub use error::{Error, Result};

// endregion: --- Modules
