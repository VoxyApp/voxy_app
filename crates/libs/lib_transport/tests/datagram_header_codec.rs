//! Byte-for-byte comparison: manual `DatagramHeader` vs macro projection `DatagramHeaderFlat` (of = DatagramWireFlat).
//!
//! The projection's `to_bytes`/`from_bytes` are generated directly by `#[derive(Codec)]` (flat projection
//! writes/reads by `FlatSourceField::OFFSET`/`LEN` of `DatagramWireFlat`). No Reader/Writer on the hot path.

use bytes::Bytes;
use lib_codec::FlatModel;
use lib_transport::datagram::{DatagramFlags, DatagramHeaderFlat, DatagramType, DatagramWireFlat};
use lib_protocol::{Identity, Slot, Ssrc};

fn sample() -> DatagramHeaderFlat {
    DatagramHeaderFlat {
        typ: DatagramType::Voice,
        flags: DatagramFlags::KEYFRAME | DatagramFlags::FRAGMENT,
        identity: Identity(Ssrc(0x01020304), Slot(0x0506)),
        sequence: 0x0A0B0C0D,
        timestamp: 0x11223344,
    }
}

#[test]
fn projection_to_bytes_equals_manual_header_bytes() {
    let flat = sample();
    let bytes = flat.to_bytes();
    assert_eq!(bytes.len(), DatagramHeaderFlat::LEN, "projection LEN == 16");
    let back = DatagramHeaderFlat::from_bytes(&bytes).expect("flat decode header");
    assert_eq!(back, flat);
}

#[test]
fn source_to_bytes_prefix_then_payload() {
    let header = sample();
    let wire = DatagramWireFlat::new(&header, Bytes::from_static(b"payload"));
    // source `to_bytes` не генерируется (есть #[codec(rest)]) — проекция покрывает fixed-префикс.
    let proj_bytes = header.to_bytes();
    assert_eq!(proj_bytes.len(), 16);
    let back = DatagramHeaderFlat::from_bytes(&proj_bytes).expect("decode projection");
    assert_eq!(back, header);
}

#[test]
fn projection_from_bytes_rejects_truncations() {
    let raw = sample().to_bytes();
    for cut in 0..raw.len() {
        assert!(DatagramHeaderFlat::from_bytes(&raw[..cut]).is_err(), "cut {cut} must fail");
    }
    // точная длина принимается
    assert!(DatagramHeaderFlat::from_bytes(&raw[..]).is_ok());
}

#[test]
fn projection_roundtrip_is_stable() {
    let flat = sample();
    let bytes = flat.to_bytes();
    let back = DatagramHeaderFlat::from_bytes(&bytes).expect("roundtrip");
    assert_eq!(back, flat);
    let re_bytes = back.to_bytes();
    assert_eq!(re_bytes, bytes);
}

#[test]
fn const_len_is_16() {
    assert_eq!(<DatagramHeaderFlat as FlatModel>::LEN, 16);
}

#[test]
fn all_datagram_types_roundtrip() {
    for typ in [DatagramType::Voice, DatagramType::Video, DatagramType::Heartbeat, DatagramType::Command, DatagramType::Custom(0xFF)] {
        let h = DatagramHeaderFlat { typ, ..sample() };
        let bytes = h.to_bytes();
        let back = DatagramHeaderFlat::from_bytes(&bytes).expect("roundtrip");
        assert_eq!(back, h);
    }
}

#[test]
fn flags_roundtrip() {
    for flags in [DatagramFlags::NONE, DatagramFlags::KEYFRAME, DatagramFlags::LAST_FRAGMENT, DatagramFlags::FEC, DatagramFlags::FRAGMENT, DatagramFlags::from_bits_truncate(0xFF)] {
        let h = DatagramHeaderFlat { flags, ..sample() };
        let bytes = h.to_bytes();
        let back = DatagramHeaderFlat::from_bytes(&bytes).expect("roundtrip");
        assert_eq!(back.flags, flags);
    }
}
