#[cfg(target_arch = "wasm32")]
pub use wasm_thread::*;

#[cfg(not(target_arch = "wasm32"))]
pub use std::thread::*;
