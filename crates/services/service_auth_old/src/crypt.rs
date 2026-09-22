use grapple_utils::b64u;
use lib_web::protocol::rand;
use lib_web::{Error, Result};
use serde::{de::DeserializeOwned, Serialize};
use std::sync::OnceLock;
use tracing::info;

use aes_gcm::{
    aead::{Aead, OsRng},
    AeadCore, Aes256Gcm, KeyInit, Nonce as AesNonce,
};
use chacha20poly1305::ChaCha20Poly1305;

// pub const ENGINE: GeneralPurpose =
// GeneralPurpose::new(&base64::alphabet::URL_SAFE, GeneralPurposeConfig::new());

#[allow(unused)]
pub trait CryptoEngine: Send + Sync {
    fn encrypt(&self, data: &[u8]) -> Result<Vec<u8>>;
    fn decrypt(&self, data: &[u8]) -> Result<Vec<u8>>;
    fn algorithm_name(&self) -> &'static str;
}

// ==================== AES-256-GCM ====================
pub struct AesEngine {
    cipher: Aes256Gcm,
}

impl AesEngine {
    pub fn new() -> Self {
        let key = Aes256Gcm::generate_key(&mut OsRng);
        Self {
            cipher: Aes256Gcm::new(&key),
        }
    }
}

impl CryptoEngine for AesEngine {
    fn encrypt(&self, data: &[u8]) -> Result<Vec<u8>> {
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let ciphertext = self
            .cipher
            .encrypt(&nonce, data)
            .map_err(|_| Error::EncryptFailed)?;

        let mut result = Vec::with_capacity(12 + ciphertext.len());
        result.extend_from_slice(nonce.as_slice());
        result.extend_from_slice(&ciphertext);
        Ok(result)
    }

    fn decrypt(&self, data: &[u8]) -> Result<Vec<u8>> {
        if data.len() < 12 {
            return Err(Error::DecryptFailed);
        }
        let (nonce_bytes, ciphertext) = data.split_at(12);
        let nonce = AesNonce::from_slice(nonce_bytes);
        let res = self
            .cipher
            .decrypt(nonce, ciphertext)
            .map_err(|_| Error::DecryptFailed)?;
        Ok(res)
    }

    fn algorithm_name(&self) -> &'static str {
        "AES-256-GCM"
    }
}

// ==================== CHACHA20-POLY1305 ====================
pub struct ChaChaEngine {
    cipher: ChaCha20Poly1305,
}

impl ChaChaEngine {
    pub fn new() -> Self {
        use chacha20poly1305::KeyInit;
        let key = chacha20poly1305::Key::from(rand::random::<[u8; 32]>());
        Self {
            cipher: ChaCha20Poly1305::new(&key),
        }
    }
}

impl CryptoEngine for ChaChaEngine {
    fn encrypt(&self, data: &[u8]) -> Result<Vec<u8>> {
        use chacha20poly1305::aead::{Aead, OsRng};

        let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);
        let ciphertext = self
            .cipher
            .encrypt(&nonce, data)
            .map_err(|_| Error::EncryptFailed)?;

        let mut result = Vec::with_capacity(12 + ciphertext.len());
        result.extend_from_slice(nonce.as_slice());
        result.extend_from_slice(&ciphertext);
        Ok(result)
    }

    fn decrypt(&self, data: &[u8]) -> Result<Vec<u8>> {
        use chacha20poly1305::aead::Aead;

        if data.len() < 12 {
            return Err(Error::DecryptFailed);
        }
        let (nonce_bytes, ciphertext) = data.split_at(12);
        let nonce = chacha20poly1305::Nonce::from_slice(nonce_bytes);
        let res = self
            .cipher
            .decrypt(nonce, ciphertext)
            .map_err(|_| Error::DecryptFailed)?;
        Ok(res)
    }

    fn algorithm_name(&self) -> &'static str {
        "ChaCha20-Poly1305"
    }
}

// ==================== ДЕТЕКЦИЯ CPU ====================
#[cfg(target_arch = "x86_64")]
fn is_aes_ni_supported() -> bool {
    std::is_x86_feature_detected!("aes")
}
#[cfg(not(target_arch = "x86_64"))]
fn is_aes_ni_supported() -> bool {
    false
}

pub static CRYPTO: OnceLock<StateCrypto> = OnceLock::new();

/// Получает глобальный экземпляр криптографического движка
///
/// # Panics
/// Паникует если `init_crypto()` не была вызвана до использования
pub fn crypto() -> &'static StateCrypto {
    CRYPTO
        .get()
        .expect("Crypto not initialized. Call `init_crypto()` at application startup")
}

/// Инициализирует криптографический движок
/// Должна быть вызвана ПЕРВОЙ в main() или при старте приложения
pub fn init_crypto() {
    CRYPTO.get_or_init(|| {
        let engine: Box<dyn CryptoEngine> = if is_aes_ni_supported() {
            info!("Using AES-256-GCM (hardware accelerated)");
            Box::new(AesEngine::new())
        } else {
            info!("Using ChaCha20-Poly1305 (constant-time)");
            Box::new(ChaChaEngine::new())
        };
        StateCrypto { engine }
    });
}

// ==================== STATECRYPTO ====================
pub struct StateCrypto {
    engine: Box<dyn CryptoEngine>,
}

impl StateCrypto {
    pub fn pack<T: Serialize>(&self, data: &T) -> Result<String> {
        use lib_web::protocol::codec::rmp_serde;
        let bytes = rmp_serde::to_vec(data).map_err(|e| Error::Serialization(e.to_string()))?;
        let encrypted = self.engine.encrypt(&bytes)?;
        Ok(b64u::encode(encrypted))
    }

    pub fn unpack<T: DeserializeOwned>(&self, s: &str) -> Result<T> {
        use lib_web::protocol::codec::rmp_serde;
        let decoded = b64u::decode(s).map_err(|_| Error::InvalidBase64)?;
        let bytes = self.engine.decrypt(&decoded)?;
        let res =
            rmp_serde::from_slice(&bytes).map_err(|e| Error::Deserialization(e.to_string()))?;
        Ok(res)
    }
}
