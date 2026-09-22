//! Asymmetric keys — thin wrappers over `ed25519-dalek` types.

use ed25519_dalek::{SigningKey as DalekSigningKey, VerifyingKey as DalekVerifyingKey};
use rand::Rng;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::{Error, Result};

/// Ed25519 signing (private) key.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct SigningKey {
    #[zeroize(skip)] // dalek type zeroizes itself internally
    inner: DalekSigningKey,
}

impl SigningKey {
    /// Generate a fresh random key.
    pub fn random() -> Self {
        let mut seed = [0u8; 32];
        rand::rng().fill_bytes(&mut seed);
        Self {
            inner: DalekSigningKey::from_bytes(&seed),
        }
    }

    pub(crate) fn inner(&self) -> &DalekSigningKey {
        &self.inner
    }

    /// Build from a raw 32-byte seed.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != 32 {
            return Err(Error::InvalidSigningKeyLength(bytes.len()));
        }
        let mut seed = [0u8; 32];
        seed.copy_from_slice(bytes);
        Ok(Self {
            inner: DalekSigningKey::from_bytes(&seed),
        })
    }

    /// Derive the corresponding verifying (public) key.
    pub fn verifying_key(&self) -> VerifyingKey {
        VerifyingKey {
            inner: self.inner.verifying_key(),
        }
    }

    /// Raw 32-byte seed.
    pub fn to_bytes(&self) -> [u8; 32] {
        self.inner.to_bytes()
    }
}

impl std::fmt::Debug for SigningKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SigningKey(<redacted>)")
    }
}

/// Ed25519 verifying (public) key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VerifyingKey {
    inner: DalekVerifyingKey,
}

impl VerifyingKey {
    /// Build from a raw 32-byte public key.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != 32 {
            return Err(Error::InvalidVerifyingKeyLength(bytes.len()));
        }
        let mut arr = [0u8; 32];
        arr.copy_from_slice(bytes);
        let inner = DalekVerifyingKey::from_bytes(&arr)
            .map_err(|_| Error::InvalidVerifyingKeyLength(bytes.len()))?;
        Ok(Self { inner })
    }

    /// Raw 32 bytes.
    pub fn to_bytes(&self) -> [u8; 32] {
        self.inner.to_bytes()
    }

    /// Access the underlying dalek type.
    pub(crate) fn inner(&self) -> &DalekVerifyingKey {
        &self.inner
    }
}
