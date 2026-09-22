//! Symmetric encryption.
//!
//! Both AES-256-GCM and ChaCha20-Poly1305 are exposed behind [`SymEngine`].
//! The wire format prepends a 12-byte nonce to the ciphertext.

pub mod aes;
pub mod chacha;
pub mod key;
pub mod state;

pub use aes::AesGcmEngine;
pub use chacha::ChaChaEngine;
pub use key::SymKey;
pub use state::StateCrypto;

use crate::error::Result;

/// Length of the nonce prepended to every ciphertext produced by `SymEngine`.
pub const NONCE_SIZE: usize = 12;

/// A symmetric AEAD cipher.
///
/// Implementations must be `Send + Sync` — engines are shared across tasks.
pub trait SymEngine: Send + Sync {
    /// Encrypt `plaintext`, return `nonce || ciphertext || tag`.
    fn encrypt(&self, plaintext: &[u8]) -> Result<Vec<u8>>;

    /// Decrypt `nonce || ciphertext || tag`, return plaintext.
    fn decrypt(&self, data: &[u8]) -> Result<Vec<u8>>;

    /// Human-readable name for logs.
    fn name(&self) -> &'static str;
}
