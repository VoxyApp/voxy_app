//! Symmetric key — 32 raw bytes with zeroing on drop.

use rand::Rng;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::{
    error::{Error, Result},
    random::TryRandom,
    secret::Secret32,
};

/// A 32-byte symmetric key.
///
/// Zeroed on drop to reduce the window where the key sits in memory.
/// Cloning is allowed but each clone is a separate copy that must be
/// zeroed independently.
#[derive(Clone, PartialEq, Eq)]
pub struct SymKey(pub(crate) Secret32);

impl SymKey {
    pub fn random() -> Self {
        Self(Secret32::try_rand().expect("OS RNG failed"))
    }

    pub fn try_random() -> crate::Result<Self> {
        Ok(Self(Secret32::try_rand()?))
    }

    pub fn from_slice(bytes: &[u8]) -> Result<Self> {
        Ok(Self(Secret32::from_slice(bytes)?))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        self.0.as_bytes()
    }
}

impl std::fmt::Debug for SymKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print the key material.
        write!(f, "SymKey(<redacted>)")
    }
}
