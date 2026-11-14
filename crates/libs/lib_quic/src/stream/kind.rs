//! Stream kind trait: the only piece of stream "type" knowledge `lib_quic` holds.
//!
//! A concrete `Kind` supplies:
//! - `KIND` — wire discriminant (u16 LE in the stream prefix).
//! - `SIZE` — maximum message payload size for this stream, in bytes.

use crate::stream::prefix::Kind;

/// Wire size of the `KIND` discriminant, in bytes.
///
/// Mirrored in the prefix layout as `[kind: KIND_SIZE][stream_id: 8]`.
/// Changing the discriminant type to `u32` requires bumping this to 4 and
/// updating `Prefix::encode`/`Prefix::decode` in lock-step.
pub const KIND_SIZE: usize = std::mem::size_of::<u16>();

pub trait QuicStreamKind {
    /// Wire discriminant, sent as `u16` LE in the stream prefix.
    const KIND: Kind;

    /// Maximum message payload size, in bytes. Used to size read/write buffers.
    const SIZE: usize;
}
