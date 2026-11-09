// region:    --- Modules

// -- Modules
mod config;
mod error;

pub mod sfu;

// -- Flatten
pub use config::service_config;
pub use error::{Error, Result};

// endregion: --- Modules
