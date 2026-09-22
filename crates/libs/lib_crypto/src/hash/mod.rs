//! Hash functions and their typed wrappers.
//!
//! Both `Sha256Hash` and `Blake3Hash` are 32-byte fixed-size values with:
//! - constant-time comparison (`ct_eq`)
//! - serde support (hex for JSON, raw bytes for MessagePack)
//! - `from_secret` / `verify` for HMAC-style usage

mod bench;
mod blake3;
mod sha256;

pub use blake3::Blake3Hash;
pub use sha256::Sha256Hash;
