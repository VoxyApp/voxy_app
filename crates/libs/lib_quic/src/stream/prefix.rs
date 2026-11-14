//! Wire prefix prepended to every opened stream.
//!
//! Layout (all fields little-endian on the wire):
//!
//! ```text
//! ┌──────────────┬──────────────────────┐
//! │ kind: u16 LE │ stream_id: u64 LE    │
//! │ KIND_SIZE    │ STREAM_ID_SIZE       │
//! └──────────────┴──────────────────────┘
//! ```
//!
//! `Prefix::encode` writes exactly `PREFIX_SIZE` bytes; `Prefix::decode` reads
//! exactly the same. This file is the single source of truth for the layout —
//! no other module should touch byte order or field sizes.

use lib_protocol::identifiers::StreamId;

use super::{Error, Result};
use crate::stream::kind::KIND_SIZE;

/// Wire size of a `StreamId` (u64 LE), in bytes.
///
/// Derived from `StreamId::SIZE`, which already encodes the invariant that
/// `StreamId` is a `u64` under `#[repr(transparent)]`.
const STREAM_ID_SIZE: usize = StreamId::SIZE;

/// Total wire size of the prefix: `KIND_SIZE + STREAM_ID_SIZE`.
///
/// `open`/`accept_bi_prefix` write and read exactly this many bytes.
pub const PREFIX_SIZE: usize = KIND_SIZE + STREAM_ID_SIZE;

/// Decoded stream preamble.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prefix {
    /// Wire discriminant of the stream kind. `lib_quic` treats it as opaque.
    pub kind: u16,
    /// Unique stream id, agreed between opener and acceptor.
    pub id: StreamId,
}

impl Prefix {
    pub const fn new(kind: u16, id: StreamId) -> Self {
        Self { kind, id }
    }

    /// Serialize to `[kind: u16 LE][stream_id: u64 LE]`.
    pub fn encode(self) -> [u8; PREFIX_SIZE] {
        let mut buf = [0u8; PREFIX_SIZE];

        // First KIND_SIZE bytes: stream kind discriminant (u16 LE).
        buf[..KIND_SIZE].copy_from_slice(&self.kind.to_le_bytes());

        // Remaining STREAM_ID_SIZE bytes: stream id (u64 LE).
        buf[KIND_SIZE..].copy_from_slice(&self.id.to_le_bytes());

        buf
    }

    /// Parse from `[kind: u16 LE][stream_id: u64 LE]`.
    pub fn decode(bytes: &[u8; PREFIX_SIZE]) -> Result<Self> {
        // Split off the trailing STREAM_ID_SIZE bytes (the id).
        let (kind_bytes, id_bytes) = bytes.rsplit_array_ref::<{ STREAM_ID_SIZE }>();

        // `kind_bytes` has len == KIND_SIZE == 2; `try_into` cannot fail.
        let kind_arr: [u8; KIND_SIZE] = kind_bytes
            .try_into()
            .expect("invariant: kind_bytes.len() == KIND_SIZE");

        let kind = u16::from_le_bytes(kind_arr);
        let id = StreamId::from_le_bytes(id_bytes).map_err(Error::from)?;

        Ok(Self { kind, id })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Representative kinds — not the full app set, just wire round-trip cases.
    const ALL_KINDS: &[u16] = &[0, 1, 2, 3, 4, 5, 0xFF, 0xFFFF];

    #[test]
    fn roundtrip_every_kind_and_id() {
        // `StreamId` is < 2^62, so cap the "max" id accordingly.
        const MAX_VALID_ID: u64 = (1u64 << 62) - 1;
        let ids: &[u64] = &[
            0,
            1,
            42,
            u32::MAX as u64,
            0x0102_0304_0506_0708,
            MAX_VALID_ID,
        ];

        for &kind in ALL_KINDS {
            for &raw in ids {
                let orig = Prefix::new(kind, StreamId::new(raw));
                let dec = Prefix::decode(&orig.encode()).expect("decode");
                assert_eq!(dec, orig, "roundtrip failed for (kind={kind}, id={raw:#x})");
            }
        }
    }

    #[test]
    fn layout_is_kind_then_id_le() {
        const MAX_VALID_ID: u64 = (1u64 << 62) - 1;
        for &kind in ALL_KINDS {
            for raw in [0u64, 1, 0x0102_0304_0506_0708, MAX_VALID_ID] {
                let bytes = Prefix::new(kind, StreamId::new(raw)).encode();

                // First KIND_SIZE bytes: kind as u16 LE.
                assert_eq!(
                    &bytes[..KIND_SIZE],
                    &kind.to_le_bytes(),
                    "kind bytes mismatch, kind={kind}",
                );

                // Remaining bytes: stream id as u64 LE.
                assert_eq!(
                    &bytes[KIND_SIZE..],
                    &raw.to_le_bytes(),
                    "id must be u64 LE, raw={raw:#x}",
                );
            }
        }
    }

    #[test]
    fn prefix_size_matches_layout() {
        assert_eq!(PREFIX_SIZE, KIND_SIZE + STREAM_ID_SIZE);
        assert_eq!(KIND_SIZE, 2, "u16 discriminant");
        assert_eq!(STREAM_ID_SIZE, 8, "u64 stream id");
    }

    #[test]
    fn decode_rejects_oversized_id() {
        // StreamId::MAX = 2^62 - 1; anything above must be rejected.
        let mut bytes = [0u8; PREFIX_SIZE];
        bytes[..KIND_SIZE].copy_from_slice(&0u16.to_le_bytes());
        bytes[KIND_SIZE..].copy_from_slice(&u64::MAX.to_le_bytes());

        assert!(
            Prefix::decode(&bytes).is_err(),
            "oversized StreamId must be rejected",
        );
    }

    #[test]
    fn distinct_pairs_do_not_collide() {
        let mut seen = std::collections::HashSet::new();
        for &kind in ALL_KINDS {
            for raw in 0u64..64 {
                assert!(
                    seen.insert(Prefix::new(kind, StreamId::new(raw)).encode()),
                    "collision for (kind={kind}, id={raw:#x})",
                );
            }
        }
    }
}
