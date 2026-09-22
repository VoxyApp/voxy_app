//! AES-256-GCM.

use aes_gcm::{
    AeadCore, Aes256Gcm, Key, Nonce,
    aead::{Aead, KeyInit, OsRng},
};

use crate::error::{Error, Result};
use crate::sym::{NONCE_SIZE, SymEngine, SymKey};

pub struct AesGcmEngine {
    cipher: Aes256Gcm,
}

impl AesGcmEngine {
    pub fn with_key(key: &SymKey) -> Self {
        Self {
            cipher: Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key.as_bytes())),
        }
    }

    pub fn random() -> Self {
        Self::with_key(&SymKey::random())
    }
}

impl SymEngine for AesGcmEngine {
    fn encrypt(&self, plaintext: &[u8]) -> Result<Vec<u8>> {
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let ct = self
            .cipher
            .encrypt(&nonce, plaintext)
            .map_err(|_| Error::SymEncryptFailed)?;

        let mut out = Vec::with_capacity(NONCE_SIZE + ct.len());
        out.extend_from_slice(nonce.as_slice());
        out.extend_from_slice(&ct);
        Ok(out)
    }

    fn decrypt(&self, data: &[u8]) -> Result<Vec<u8>> {
        if data.len() < NONCE_SIZE + 16 {
            return Err(Error::PayloadTooShort {
                min: NONCE_SIZE + 16,
                got: data.len(),
            });
        }
        let (nonce_bytes, ct) = data.split_at(NONCE_SIZE);
        let nonce = Nonce::from_slice(nonce_bytes);
        self.cipher
            .decrypt(nonce, ct)
            .map_err(|_| Error::SymDecryptFailed)
    }

    fn name(&self) -> &'static str {
        "AES-256-GCM"
    }
}
