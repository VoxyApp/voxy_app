use lib_crypto::random::{self, Random};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct StreamId(u64);

#[derive(Debug, thiserror::Error)]
pub enum StreamIdError {
    #[error("stream id {0} exceeds 2^62-1")]
    OutOfRange(u64),
    #[error("parse: {0}")]
    Parse(#[from] std::num::ParseIntError),
}

impl StreamId {
    pub const SIZE: usize = std::mem::size_of::<Self>();
    pub const MAX: u64 = (1 << 62) - 1;

    pub const fn new(raw: u64) -> Self {
        if raw > Self::MAX {
            panic!("Invalid value, should be an integer less than 2^62")
        }
        Self(raw)
    }

    /// Non-panicking constructor for untrusted input (wire, CLI, config).
    pub const fn try_new(raw: u64) -> Result<Self, StreamIdError> {
        if raw > Self::MAX {
            Err(StreamIdError::OutOfRange(raw))
        } else {
            Ok(Self(raw))
        }
    }

    /// `const`-friendly equality. `PartialEq::eq` is not `const fn`, but the
    /// underlying `u64` comparison is, so this gives a `const` path where
    /// `==` can't be used (e.g. inside another `const fn`).
    #[inline(always)]
    pub const fn eq_const(&self, other: &Self) -> bool {
        self.0 == other.0
    }

    #[inline(always)]
    pub fn from_le_bytes(bytes: &[u8; Self::SIZE]) -> Result<Self, StreamIdError> {
        Self::try_new(u64::from_le_bytes(*bytes))
    }

    #[inline(always)]
    pub const fn to_le_bytes(&self) -> [u8; Self::SIZE] {
        self.0.to_le_bytes()
    }

    #[inline(always)]
    pub const fn raw(&self) -> u64 {
        self.0
    }
}

impl TryFrom<u64> for StreamId {
    type Error = StreamIdError;
    fn try_from(raw: u64) -> Result<Self, Self::Error> {
        Self::try_new(raw)
    }
}

impl From<StreamId> for u64 {
    fn from(v: StreamId) -> u64 {
        v.0
    }
}

impl Random for StreamId {
    fn rand() -> Self {
        Self::new(random::random_range(0..=Self::MAX))
    }
}

impl fmt::Display for StreamId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "StreamId({})", self.0)
    }
}

impl FromStr for StreamId {
    type Err = StreamIdError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let raw = s.parse::<u64>()?;
        Self::try_new(raw)
    }
}

impl PartialEq<u64> for StreamId {
    #[inline(always)]
    fn eq(&self, other: &u64) -> bool {
        self.0 == *other
    }
}

impl PartialEq<StreamId> for u64 {
    #[inline(always)]
    fn eq(&self, other: &StreamId) -> bool {
        *self == other.0
    }
}
