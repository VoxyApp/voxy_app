use std::fmt;

use super::{Error, Result};
use bytes::Bytes;
use ed25519_dalek::Signature as DalekSignature;

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signature(pub [u8; Signature::SIZE]);

impl Signature {
    pub const SIZE: usize = 64;

    /// Create signature from bytes (checks length)
    pub fn from_bytes(bytes: Bytes) -> Result<Self> {
        if bytes.len() != Self::SIZE {
            return Err(Error::InvalidSignatureLength);
        }
        let mut sig = [0u8; Self::SIZE];
        sig.copy_from_slice(&bytes);
        Ok(Signature(sig))
    }

    pub fn from_slice(data: &[u8]) -> Result<Self> {
        if data.len() != Self::SIZE {
            return Err(Error::InvalidSignatureLength);
        }
        let mut sig = [0u8; Self::SIZE];
        sig.copy_from_slice(&data);
        Ok(Signature(sig))
    }

    /// Convert to dalek signature for verification
    pub fn to_dalek(&self) -> DalekSignature {
        DalekSignature::from_bytes(&self.0)
    }

    /// View as bytes slice
    pub const fn as_bytes(&self) -> [u8; Signature::SIZE] {
        self.0
    }
}

impl AsRef<[u8; Signature::SIZE]> for Signature {
    fn as_ref(&self) -> &[u8; Signature::SIZE] {
        &self.0
    }
}

impl fmt::Display for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0.iter().take(8) {
            write!(f, "{:02x}", byte)?;
        }
        write!(f, "...")
    }
}
