//! `StateCrypto` — high-level wrapper for packing serde values into
//! encrypted, URL-safe base64 strings.

use std::sync::Arc;

use grapple_utils::b64u;
use serde::{Serialize, de::DeserializeOwned};

use crate::SymKey;
use crate::detect::has_aes_ni;
use crate::error::{Error, Result};
use crate::sym::{AesGcmEngine, ChaChaEngine, SymEngine};

/// Packs serde values into encrypted b64u strings and back.
///
/// On creation, picks the best engine for the current CPU:
/// - AES-256-GCM if AES-NI is available.
/// - ChaCha20-Poly1305 otherwise.
pub struct StateCrypto {
    engine: Box<dyn SymEngine>,
}

impl StateCrypto {
    /// Auto-select the engine based on CPU support.
    pub fn random() -> Arc<Self> {
        let key = SymKey::random();
        Self::with_key(&key)
    }

    /// Auto-select the engine based on CPU support with key.
    pub fn with_key(key: &SymKey) -> Arc<Self> {
        let engine: Box<dyn SymEngine> = if has_aes_ni() {
            tracing::info!("StateCrypto engine: AES-256-GCM (hardware accelerated)");
            Box::new(AesGcmEngine::with_key(key))
        } else {
            tracing::info!("StateCrypto engine: ChaCha20-Poly1305 (software)");
            Box::new(ChaChaEngine::with_key(key))
        };
        Arc::new(Self { engine })
    }

    /// Force a specific engine (tests, or explicit choice).
    pub fn with_engine(engine: Box<dyn SymEngine>) -> Arc<Self> {
        Arc::new(Self { engine })
    }

    /// Name of the active engine.
    pub fn engine_name(&self) -> &'static str {
        self.engine.name()
    }

    /// Serialize + encrypt + b64u.
    pub fn pack<T: Serialize>(&self, value: &T) -> Result<String> {
        let bytes = rmp_serde::to_vec(value).map_err(|e| Error::Serialize(e.to_string()))?;
        let ciphertext = self.engine.encrypt(&bytes)?;
        Ok(b64u::encode(ciphertext))
    }

    /// b64u + decrypt + deserialize.
    pub fn unpack<T: DeserializeOwned>(&self, s: &str) -> Result<T> {
        let ciphertext = b64u::decode(s).map_err(|_| Error::InvalidBase64)?;
        let plaintext = self.engine.decrypt(&ciphertext)?;
        let value =
            rmp_serde::from_slice(&plaintext).map_err(|e| Error::Deserialize(e.to_string()))?;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use crate::sym::{AesGcmEngine, ChaChaEngine, StateCrypto};
    use serde::{Deserialize, Serialize};

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Sample {
        id: u32,
        name: String,
        perms: [u8; 16],
    }

    fn sample() -> Sample {
        Sample {
            id: 42,
            name: "hello".into(),
            perms: [7u8; 16],
        }
    }

    #[test]
    fn round_trip_aes() {
        let crypto = StateCrypto::with_engine(Box::new(AesGcmEngine::random()));
        let packed = crypto.pack(&sample()).unwrap();
        let back: Sample = crypto.unpack(&packed).unwrap();
        assert_eq!(sample(), back);
    }

    #[test]
    fn round_trip_chacha() {
        let crypto = StateCrypto::with_engine(Box::new(ChaChaEngine::random()));
        let packed = crypto.pack(&sample()).unwrap();
        let back: Sample = crypto.unpack(&packed).unwrap();
        assert_eq!(sample(), back);
    }

    #[test]
    fn tampered_ciphertext_fails() {
        let crypto = StateCrypto::random();
        let packed = crypto.pack(&sample()).unwrap();

        let mut bytes = packed.into_bytes();
        let mid = bytes.len() / 2;
        bytes[mid] = if bytes[mid] == b'A' { b'B' } else { b'A' };
        let tampered = String::from_utf8(bytes).unwrap();

        assert!(crypto.unpack::<Sample>(&tampered).is_err());
    }

    #[test]
    fn different_packs_have_different_nonces() {
        let crypto = StateCrypto::random();
        let a = crypto.pack(&sample()).unwrap();
        let b = crypto.pack(&sample()).unwrap();
        assert_ne!(a, b, "nonce must be unique per pack");
    }
}
