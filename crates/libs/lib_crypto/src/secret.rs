// lib_crypto/src/secret.rs

use rand::{TryRng, rngs::SysRng};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::random::TryRandom;

pub type Secret8 = Secret<8>;
pub type Secret16 = Secret<16>;
pub type Secret32 = Secret<32>;
pub type Secret64 = Secret<64>;
pub type Secret128 = Secret<128>;

/// N-байтный секрет с затиранием при drop.
///
/// Хешируется через `Sha256Hash::from_secret` / `Blake3Hash::from_secret`.
/// Для удобства есть алиасы `Secret8`, `Secret16`, `Secret32`, `Secret64`, `Secret128`.
#[repr(transparent)]
#[derive(Clone, Eq, Zeroize, ZeroizeOnDrop)]
pub struct Secret<const N: usize>(pub(crate) [u8; N]);

impl<const N: usize> PartialEq for Secret<N> {
    /// Constant-time comparison.
    fn eq(&self, other: &Self) -> bool {
        use subtle::ConstantTimeEq;
        self.0.ct_eq(&other.0).into()
    }
}

impl<const N: usize> Secret<N> {
    pub const fn len(&self) -> usize {
        N
    }

    pub const fn zeroed() -> Self {
        Self([0; N])
    }

    pub const fn from_bytes(bytes: [u8; N]) -> Self {
        Self(bytes)
    }

    pub fn from_slice(slice: &[u8]) -> crate::Result<Self> {
        if slice.len() != N {
            return Err(crate::Error::InvalidSecretLength {
                expected: N,
                got: slice.len(),
            });
        }
        let mut secret = Self::zeroed();
        secret.0.copy_from_slice(slice);
        Ok(secret)
    }

    pub const fn as_bytes(&self) -> [u8; N] {
        self.0
    }

    pub const fn as_ref(&self) -> &[u8; N] {
        &self.0
    }
}

impl<const N: usize> From<[u8; N]> for Secret<N> {
    fn from(bytes: [u8; N]) -> Self {
        Self::from_bytes(bytes)
    }
}

impl<const N: usize> From<&[u8; N]> for Secret<N> {
    fn from(bytes: &[u8; N]) -> Self {
        let mut secret = Self::zeroed();
        secret.0.copy_from_slice(bytes);
        secret
    }
}

impl<const N: usize> TryRandom for Secret<N> {
    fn try_rand() -> crate::Result<Self> {
        let mut secret = Self::zeroed();
        SysRng.try_fill_bytes(&mut secret.0)?;
        Ok(secret)
    }
}

impl<const N: usize> Default for Secret<N> {
    fn default() -> Self {
        Self::zeroed()
    }
}

impl<const N: usize> std::fmt::Debug for Secret<N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Secret<{}>(<redacted>)", N)
    }
}
