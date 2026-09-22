//! Ed25519 signer + verifier.

use ed25519_dalek::{Signature as DalekSignature, Signer as _, Verifier as _};

use crate::asym::key::{SigningKey, VerifyingKey};
use crate::asym::{AsymSigner, AsymVerifier};
use crate::error::{Error, Result};

/// Ed25519 signer.
pub struct Ed25519Signer {
    key: SigningKey,
}

impl Ed25519Signer {
    pub fn new(key: SigningKey) -> Self {
        Self { key }
    }

    pub fn random() -> Self {
        Self::new(SigningKey::random())
    }

    /// Public key corresponding to this signer.
    pub fn verifying_key(&self) -> VerifyingKey {
        self.key.verifying_key()
    }

    /// Raw private key bytes (32 bytes seed).
    pub fn signing_key_bytes(&self) -> [u8; 32] {
        self.key.to_bytes()
    }
}

impl AsymSigner for Ed25519Signer {
    fn sign(&self, message: &[u8]) -> Result<[u8; 64]> {
        let sig = self.key.inner().sign(message);
        Ok(sig.to_bytes())
    }

    fn name(&self) -> &'static str {
        "Ed25519"
    }
}

pub struct Ed25519Verifier {
    key: VerifyingKey,
}

impl Ed25519Verifier {
    pub fn new(key: VerifyingKey) -> Self {
        Self { key }
    }
}

impl AsymVerifier for Ed25519Verifier {
    fn verify(&self, message: &[u8], signature: &[u8; 64]) -> Result<()> {
        let sig = DalekSignature::from_bytes(signature);
        self.key
            .inner()
            .verify(message, &sig)
            .map_err(|_| Error::VerifyFailed)
    }

    fn name(&self) -> &'static str {
        "Ed25519"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asym::{Ed25519Signer, Ed25519Verifier};

    #[test]
    fn sign_and_verify_round_trip() {
        let signer = Ed25519Signer::random();
        let verifier = Ed25519Verifier::new(signer.verifying_key());

        let msg = b"hello world";
        let sig = signer.sign(msg).unwrap();
        verifier.verify(msg, &sig).unwrap();
    }

    #[test]
    fn wrong_message_fails() {
        let signer = Ed25519Signer::random();
        let verifier = Ed25519Verifier::new(signer.verifying_key());

        let sig = signer.sign(b"hello").unwrap();
        assert!(verifier.verify(b"goodbye", &sig).is_err());
    }

    #[test]
    fn wrong_key_fails() {
        let signer1 = Ed25519Signer::random();
        let signer2 = Ed25519Signer::random();
        let verifier2 = Ed25519Verifier::new(signer2.verifying_key());

        let sig = signer1.sign(b"hello").unwrap();
        assert!(verifier2.verify(b"hello", &sig).is_err());
    }

    #[test]
    fn key_round_trip_bytes() {
        let signer = Ed25519Signer::random();
        let seed = signer.signing_key_bytes();

        let reconstructed = Ed25519Signer::new(crate::asym::SigningKey::from_bytes(&seed).unwrap());
        assert_eq!(
            signer.verifying_key().to_bytes(),
            reconstructed.verifying_key().to_bytes(),
        );
    }
}
