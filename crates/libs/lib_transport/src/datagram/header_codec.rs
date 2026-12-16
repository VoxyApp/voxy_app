//! Macro-based flat datagram: parity + speed benchmarks against hand-written `DatagramHeader`.
//!
//! `DatagramWireFlat`   — full datagram (header fields + raw payload), `#[codec(flat)]` source.
//! `DatagramHeaderFlat` — projection of `DatagramWireFlat` (= hand `DatagramHeader`), 16 bytes LE.
//! `DatagramRouteFlat`  — sparse projection (`typ` + `identity`) of `DatagramWireFlat`, 8 bytes.

use crate::datagram::{DatagramFlags, DatagramType};
use bytes::Bytes;
use lib_codec::{Codec, FlatEncode, FlatModel, Writer};
use lib_protocol::Identity;

/// Full datagram — the single source of truth for frame layout. Fields in wire byte order:
/// typ(1) flags(1) identity(6) sequence(4) timestamp(4) payload(raw trailing).
#[repr(C)]
#[derive(Debug, Clone, PartialEq, Eq, Codec)]
#[codec(flat, name = "datagram_wire_flat", version = 1)]
pub struct DatagramWireFlat {
    pub typ: DatagramType,
    pub flags: DatagramFlags,
    pub identity: Identity,
    pub sequence: u32,
    pub timestamp: u32,
    /// Trailing raw bytes — `#[codec(rest)]` (zero-copy remainder, no length prefix).
    #[codec(rest)]
    pub payload: Bytes,
}

impl DatagramWireFlat {
    pub const HEADER_LEN: usize = 16;

    pub fn new(header: &DatagramHeaderFlat, payload: Bytes) -> Self {
        Self {
            typ: header.typ,
            flags: header.flags,
            identity: header.identity,
            sequence: header.sequence,
            timestamp: header.timestamp,
            payload,
        }
    }

    pub fn roundtrip_bytes(&self) -> (Vec<u8>, Writer) {
        let mut w = Writer::new();
        self.flat_encode(&mut w).expect("flat encode wire");
        (w.as_slice().to_vec(), w)
    }
}

/// Header projection: the 5 header fields of `DatagramWireFlat` (16 bytes LE).
/// `to_bytes()` and `from_bytes(&[u8])` are generated directly by `#[derive(Codec)]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Codec)]
#[codec(flat, of = DatagramWireFlat)]
pub struct DatagramHeaderFlat {
    pub typ: DatagramType,
    pub flags: DatagramFlags,
    pub identity: Identity,
    pub sequence: u32,
    pub timestamp: u32,
}

impl DatagramHeaderFlat {
    #[inline(always)]
    pub const fn size() -> usize {
        Self::LEN
    }

    pub fn flat_roundtrip(&self) -> ([u8; 16], Self) {
        let bytes = self.to_bytes();
        let decoded = Self::from_bytes(&bytes).expect("flat decode header");
        (bytes, decoded)
    }
}

/// Sparse projection: `typ` (offset 0, len 1) + `identity` (offset 2, len 6) of `DatagramWireFlat`, 8 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Codec)]
#[codec(flat, of = DatagramWireFlat)]
pub struct DatagramRouteFlat {
    pub typ: DatagramType,
    pub identity: Identity,
}

impl DatagramRouteFlat {
    #[inline(always)]
    pub const fn size() -> usize {
        Self::MIN_LEN
    }
}
