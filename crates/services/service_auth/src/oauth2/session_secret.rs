// ./src/oauth2/secrets.rs

use lib_crypto::{hash::Sha256Hash, random::TryRandom, secret::Secret32};

#[repr(transparent)]
#[derive(Clone, PartialEq, Eq)]
pub struct SessionSecret(pub Secret32);

impl SessionSecret {
    pub fn try_rand() -> lib_crypto::Result<Self> {
        Ok(Self(Secret32::try_rand()?))
    }

    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(Secret32::from_bytes(bytes))
    }

    pub const fn as_bytes(&self) -> [u8; 32] {
        self.0.as_bytes()
    }

    pub const fn as_ref(&self) -> &[u8; 32] {
        self.0.as_ref()
    }

    pub fn hash(&self) -> Sha256Hash {
        Sha256Hash::from_secret(&self.0)
    }
}

impl std::fmt::Debug for SessionSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SessionSecret(<redacted>)")
    }
}
