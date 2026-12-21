#[cfg(target_arch = "wasm32")]
pub use wasm_thread::*;

#[cfg(not(target_arch = "wasm32"))]
pub use std::thread::*;

#[cfg(target_arch = "wasm32")]
pub fn yield_now() {
    // На WASM однопоточный рантайм: кооперативный yield не нужен.
    // Можно no-op, либо (если есть async-контекст) — spin_loop hint.
    std::hint::spin_loop();
}
