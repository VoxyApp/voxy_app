//! Platform lifecycle belongs to the binary, not the reusable app library.
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
pub(super) use native::run;
#[cfg(target_arch = "wasm32")]
pub(super) use web::run;

// Keep the build-time address borrowed until VoxyApp takes ownership.
const SFU_ADDRESS: &str = match option_env!("ADDRESS") {
    Some(address) => address,
    None => "https://127.0.0.1:54321",
};
