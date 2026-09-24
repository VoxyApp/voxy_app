//! Errors for the crypto layer.

use thiserror::Error;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    // ---- Symmetric ----
    #[error("symmetric encryption failed")]
    SymEncryptFailed,

    #[error("symmetric decryption failed (wrong key, tampered data, or corrupted nonce)")]
    SymDecryptFailed,

    #[error("invalid symmetric key length: expected 32, got {0}")]
    InvalidSymKeyLength(usize),

    // ---- Asymmetric ----
    #[error("signing failed")]
    SignFailed,

    #[error("signature verification failed")]
    VerifyFailed,

    #[error("invalid signing key length: expected 32, got {0}")]
    InvalidSigningKeyLength(usize),

    #[error("invalid verifying key length: expected 32, got {0}")]
    InvalidVerifyingKeyLength(usize),

    #[error("invalid signature length: expected 64, got {0}")]
    InvalidSignatureLength(usize),

    // ---- Encoding ----
    #[error("invalid base64")]
    InvalidBase64,

    #[error("payload too short: min {min}, got {got}")]
    PayloadTooShort { min: usize, got: usize },

    // ---- Serialization ----
    #[error("serialize failed: {0}")]
    Serialize(String),

    #[error("deserialize failed: {0}")]
    Deserialize(String),

    #[error("invalid sha256 hash length: expected 32, got {0}")]
    InvalidSha256HashLength(usize),

    #[error("invalid blake3 hash length")]
    InvalidBlake3HashLength,

    #[error("invalid secret length: expected {expected}, got {got}")]
    InvalidSecretLength { expected: usize, got: usize },

    #[error("error with system rng: {0}")]
    SysRng(#[from] rand::rngs::SysError),
}
