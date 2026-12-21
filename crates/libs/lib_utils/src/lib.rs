pub mod alloc;
#[cfg(all(
    feature = "file",
    not(all(
        target_family = "wasm",
        target_vendor = "unknown",
        target_os = "unknown"
    ))
))]
pub mod file;
#[cfg(feature = "runtime")]
pub mod runtime;
#[cfg(feature = "state")]
pub mod state;
pub mod test;
pub mod thread;
pub mod time;

mod uri_builder;

pub use uri_builder::UriBuilder;
