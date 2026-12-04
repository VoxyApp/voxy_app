// region:    --- Modules

// -- Modules

mod config;
mod error;

#[cfg(test)]
mod headless_alloc_test;

#[cfg(not(target_arch = "wasm32"))]
pub mod storage;

pub(crate) mod media;
pub mod voxy_ui;

// -- Flatten
pub use config::{StartupConfig, StartupError, StartupMode, StartupPaths, service_config};
#[cfg(not(target_arch = "wasm32"))]
pub mod message_runtime;
#[cfg(target_arch = "wasm32")]
#[path = "message_runtime/web.rs"]
pub mod message_runtime;
pub mod message_server;
pub use error::{Error, Result};

// -- Global allocator for allocation tracking (active in debug builds and when alloc-profiling feature is enabled)
#[cfg(any(debug_assertions, feature = "alloc-profiling"))]
#[global_allocator]
static GLOBAL_ALLOC: voxy_common::alloc::tracker::CountingAllocator =
    voxy_common::alloc::tracker::CountingAllocator;

// endregion: --- Modules
