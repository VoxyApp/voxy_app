// region:    --- Modules

mod config;
mod error;

pub mod consts;
pub mod init;
pub mod orchestrator;
pub mod role;
pub mod state;
pub mod streams;

// -- Flatten
pub use config::service_config;
pub use error::{Error, Result};
pub use role::VoiceService;

// endregion: --- Modules
