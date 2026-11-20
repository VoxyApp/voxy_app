//! Stream kind trait: the only piece of stream "type" knowledge the transport
//! core holds.
//!
//! A concrete `Kind` supplies:
//! - `KIND` — wire discriminant (u16 LE in the stream prefix).
//! - `SIZE` — maximum message payload size for this stream, in bytes.

use serde::{Deserialize, Serialize};

/// Wire size of the `KIND` discriminant, in bytes.
///
/// Mirrored in the prefix layout as `[kind: KIND_SIZE][stream_id: 8]`.
/// Changing the discriminant type to `u32` requires bumping this to 4 and
/// updating `Prefix::encode`/`Prefix::decode` in lock-step.
pub const KIND_SIZE: usize = std::mem::size_of::<u16>();

pub trait StreamKind {
    /// Wire discriminant, sent as `u16` LE in the stream prefix.
    const KIND: Kind;

    /// Maximum message payload size, in bytes. Used to size read/write buffers.
    const SIZE: usize;
}

/// Wire-level discriminant of a stream kind.
///
/// Newtype over the raw `u16` so the field is not interchangeable with any
/// other `u16` in scope. The actual meaning of the value (Control, Chat,
/// VoiceControl, …) is defined by service crates, not by `lib_transport` — this
/// type only carries the number.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Kind(pub u16);

impl Kind {
    pub const fn new(raw: u16) -> Self {
        Self(raw)
    }

    pub const fn raw(self) -> u16 {
        self.0
    }

    #[inline(always)]
    pub const fn eq_const(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl From<u16> for Kind {
    fn from(raw: u16) -> Self {
        Self(raw)
    }
}

impl From<Kind> for u16 {
    fn from(kind: Kind) -> u16 {
        kind.0
    }
}

/// Lets callers compare `Kind` against raw `u16` constants without `.raw()`.
impl PartialEq<u16> for Kind {
    fn eq(&self, other: &u16) -> bool {
        self.0 == *other
    }
}

impl PartialEq<Kind> for u16 {
    fn eq(&self, other: &Kind) -> bool {
        *self == other.0
    }
}

/// For logs: `kind = %prefix.kind` prints just the number (`5`), not `Kind(5)`.
impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
