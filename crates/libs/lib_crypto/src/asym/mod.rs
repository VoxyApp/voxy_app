//! Asymmetric signing and verification.

pub mod ed25519;
pub mod key;

pub use ed25519::{Ed25519Signer, Ed25519Verifier};
pub use key::{SigningKey, VerifyingKey};

use crate::error::Result;

/// A signer — holds a private key and can produce signatures.
///
/// Not `Send + Sync` by default because signers typically live in one
/// place (the token service). Wrap in `Arc<dyn AsymSigner>` if you need
/// to share across tasks.
pub trait AsymSigner {
    /// Sign `message`, return 64-byte Ed25519-style signature.
    fn sign(&self, message: &[u8]) -> Result<[u8; 64]>;

    /// Algorithm name for logs.
    fn name(&self) -> &'static str;
}

/// A verifier — holds a public key and checks signatures.
///
/// `Send + Sync` because verifiers are often shared.
pub trait AsymVerifier: Send + Sync {
    /// Verify that `signature` is valid for `message` under this key.
    fn verify(&self, message: &[u8], signature: &[u8; 64]) -> Result<()>;

    /// Algorithm name for logs.
    fn name(&self) -> &'static str;
}
