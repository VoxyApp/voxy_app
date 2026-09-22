//! ChaCha20-Poly1305.

use chacha20poly1305::{
    ChaCha20Poly1305, Key, Nonce,
    aead::{Aead, KeyInit, OsRng},
};
use rand::Rng;

use crate::error::{Error, Result};
use crate::sym::{NONCE_SIZE, SymEngine, SymKey};

pub struct ChaChaEngine {
    cipher: ChaCha20Poly1305,
}

impl ChaChaEngine {
    pub fn with_key(key: &SymKey) -> Self {
        Self {
            cipher: ChaCha20Poly1305::new(Key::from_slice(key.as_bytes())),
        }
    }

    pub fn random() -> Self {
        Self::with_key(&SymKey::random())
    }
}

impl SymEngine for ChaChaEngine {
    fn encrypt(&self, plaintext: &[u8]) -> Result<Vec<u8>> {
        let mut nonce_bytes = [0u8; NONCE_SIZE];
        rand::rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);

        let ct = self
            .cipher
            .encrypt(nonce, plaintext)
            .map_err(|_| Error::SymEncryptFailed)?;

        let mut out = Vec::with_capacity(NONCE_SIZE + ct.len());
        out.extend_from_slice(&nonce_bytes);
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
        "ChaCha20-Poly1305"
    }
}
