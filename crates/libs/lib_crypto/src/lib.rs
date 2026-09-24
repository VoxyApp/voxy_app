//! # lib_crypto
//!
//! Two families of primitives:
//!
//! - **`sym`** — symmetric AEAD (AES-256-GCM, ChaCha20-Poly1305).
//!   Used for state/token packing, E2EE payloads, anything that must
//!   stay confidential between two parties that share a key.
//!
//! - **`asym`** — asymmetric signing (Ed25519).
//!   Used for token signatures, verifiable claims, anything the holder
//!   of a public key must be able to verify without the secret.
//!
//! ## Not for password hashing
//!
//! Password hashing (argon2 with salt) lives in `grapple_pwd`. This crate
//! is for fast symmetric and asymmetric operations, not slow KDFs.
//!
//! ## Quick start
//!
//! ```no_run
//! use lib_crypto::sym::StateCrypto;
//! use serde::{Serialize, Deserialize};
//!
//! #[derive(Serialize, Deserialize)]
//! struct MyData { hello: String }
//!
//! let crypto = StateCrypto::random();
//! let packed = crypto.pack(&MyData { hello: "world".into() }).unwrap();
//! let unpacked: MyData = crypto.unpack(&packed).unwrap();
//! assert_eq!(unpacked.hello, "world");
//! ```

pub mod asym;
pub mod hash;
pub mod random;
pub mod secret;
pub mod sym;

mod detect;
mod error;

pub mod hex {
    pub use hex::*;
}

pub use detect::has_aes_ni;
pub use error::{Error, Result};

// Convenience re-exports for common paths.
pub use asym::{
    AsymSigner, AsymVerifier, Ed25519Signer, Ed25519Verifier, SigningKey, VerifyingKey,
};
pub use sym::{NONCE_SIZE, StateCrypto, SymEngine, SymKey};
