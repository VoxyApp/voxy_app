// region:    --- Modules

// -- Modules
#[cfg(debug_assertions)]
pub mod alloc;
mod config;
mod error;

pub(crate) mod media;
pub mod shared_str;
pub mod voxy_ui;

// -- Flatten
pub use config::service_config;
pub use error::{Error, Result};

// endregion: --- Modules
