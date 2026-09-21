//! # lib_protocol
//! Единый бинарный протокол для Voxy на базе MessagePack

#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(feature = "codec")]
pub mod codec;
#[cfg(feature = "commands")]
pub mod commands;
#[cfg(feature = "envelope")]
pub mod envelope;
pub mod error;
#[cfg(feature = "events")]
pub mod events;
#[cfg(feature = "identifiers")]
pub mod identifiers;
#[cfg(feature = "types")]
pub mod types;

#[cfg(feature = "perm_mask")]
pub mod perm_mask;

#[cfg(feature = "state")]
pub mod state;

pub mod macros;

#[cfg(feature = "handler")]
pub mod handler;

pub mod rand {
    pub use rand::*;
}

pub mod hex {
    pub use hex::*;
}

pub mod bytes {
    pub use bytes::*;
}

mod utils;

// Реэкспорт основного
#[cfg(feature = "codec")]
pub use codec::{decode, encode, from_bytes, to_bytes, Decoder, Encoder};
#[cfg(feature = "envelope")]
pub use envelope::Envelope;
pub use error::{Error, Result};
#[cfg(feature = "perm_mask")]
pub use perm_mask::PermMask;
#[cfg(feature = "types")]
pub use types::*;

// Версия протокола
pub const PROTOCOL_VERSION: u16 = 1;
