#[cfg(target_arch = "wasm32")]
pub use tokio_with_wasm as tokio;

#[cfg(not(target_arch = "wasm32"))]
pub use tokio;

#[cfg(target_arch = "wasm32")]
pub use futures_util::io::{AsyncReadExt, AsyncWriteExt};

#[cfg(not(target_arch = "wasm32"))]
pub use tokio::io::{AsyncReadExt, AsyncWriteExt};
