//! `StateSecret` — cookie `auth_secret`, связывает packed state
//! с браузером пользователя.
//!
//! На `/authorize` генерируется случайный `StateSecret`, хеш кладётся
//! в `PackedAuthorizeState.cookie_hash`. Сам секрет — в HttpOnly cookie.
//! На каждом шаге flow проверяется `state.cookie_hash == hash(cookie)`,
//! что отсекает подмену packed-блоба (например, из Referer-заголовка).

use crate::consts::oauth2;
use crate::error::{Error, Result};
use grapple_utils::b64u;
use lib_auth::State;
use lib_crypto::random::TryRandom;
use lib_crypto::{hash::Sha256Hash, secret::Secret32};
use tower_cookies::Cookies;
use tower_cookies::cookie::{Cookie, SameSite};

// =============================================================
// StateSecret
// =============================================================

#[derive(Clone, PartialEq, Eq)]
pub struct StateSecret(pub Secret32);

impl StateSecret {
    pub fn try_rand() -> lib_crypto::Result<Self> {
        Ok(Self(Secret32::try_rand()?))
    }

    pub fn as_secret(&self) -> Secret32 {
        self.0.clone()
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

    pub fn to_base64(&self) -> String {
        b64u::encode(self.0.as_ref())
    }

    pub fn from_base64(s: &str) -> Result<Self> {
        let bytes = b64u::decode(s).map_err(|_| Error::Crypto(lib_crypto::Error::InvalidBase64))?;
        Ok(Self(Secret32::from_slice(&bytes)?))
    }
}

impl std::fmt::Debug for StateSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "StateSecret(<redacted>)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrip() {
        let secret = StateSecret::try_rand().unwrap();
        let encoded = secret.to_base64();
        let decoded = StateSecret::from_base64(&encoded).unwrap();
        assert_eq!(secret.as_bytes(), decoded.as_bytes());
    }

    #[test]
    fn from_base64_rejects_wrong_length() {
        use grapple_utils::b64u;
        let short = b64u::encode(&[0u8; 16]);
        assert!(StateSecret::from_base64(&short).is_err());
    }

    #[test]
    fn from_base64_rejects_invalid_b64() {
        assert!(StateSecret::from_base64("not!valid!b64!").is_err());
    }

    #[test]
    fn hash_is_stable() {
        let secret = StateSecret::try_rand().unwrap();
        assert_eq!(secret.hash().as_bytes(), secret.hash().as_bytes());
    }
}
