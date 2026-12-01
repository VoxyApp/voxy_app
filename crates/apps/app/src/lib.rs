// region:    --- Modules

// -- Modules
#[cfg(any(debug_assertions, test))]
pub mod alloc;
mod config;
mod error;
#[cfg(test)]
mod headless_alloc_test;

pub(crate) mod media;
pub mod shared_str;
pub mod voxy_ui;

// -- Flatten
pub use config::service_config;
pub use error::{Error, Result};

// endregion: --- Modules
