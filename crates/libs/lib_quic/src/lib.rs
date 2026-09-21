pub mod client;
pub mod datagram;
pub mod jitter;
pub mod server;
pub mod stream;
pub mod tls;

pub mod quinn {
    pub use quinn::*;
}

mod error;

pub use error::{Error, Result};
use lib_protocol::Random;

#[repr(transparent)]
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, Hash)]
pub struct Ssrc(pub u32);

impl std::fmt::Display for Ssrc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl Random for Ssrc {
    fn rand() -> Self {
        Self(rand::random())
    }
}

impl Ssrc {
    pub const fn to_le_bytes(&self) -> [u8; 4] {
        self.0.to_le_bytes()
    }

    pub const fn from_le_bytes(bytes: [u8; 4]) -> Self {
        Self(u32::from_le_bytes(bytes))
    }
}
