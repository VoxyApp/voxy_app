//! Symmetric key — 32 raw bytes with zeroing on drop.

use rand::Rng;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::{Error, Result};

/// A 32-byte symmetric key.
///
/// Zeroed on drop to reduce the window where the key sits in memory.
/// Cloning is allowed but each clone is a separate copy that must be
/// zeroed independently.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct SymKey(pub(crate) [u8; 32]);

impl SymKey {
    /// Generate a fresh random key from the OS RNG.
    pub fn random() -> Self {
        let mut bytes = [0u8; 32];
        rand::rng().fill_bytes(&mut bytes);
        Self(bytes)
    }

    /// Build from an explicit 32-byte slice.
    pub fn from_slice(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != 32 {
            return Err(Error::InvalidSymKeyLength(bytes.len()));
        }
        let mut key = [0u8; 32];
        key.copy_from_slice(bytes);
        Ok(Self(key))
    }

    /// Borrow raw bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl std::fmt::Debug for SymKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print the key material.
        write!(f, "SymKey(<redacted>)")
    }
}
