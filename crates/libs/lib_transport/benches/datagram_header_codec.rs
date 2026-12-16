//! Benchmark: manual `DatagramHeader` vs macro projection `DatagramHeaderFlat` (of = DatagramWireFlat).
//!
//! The projection's `to_bytes`/`from_bytes` are generated directly by `#[derive(Codec)]` and operate
//! on a stack array by `FlatSourceField::OFFSET`/`LEN` — no Reader/Writer/alloc on the hot path.
//! Parity is asserted byte-for-byte against the hand `DatagramHeader::to_bytes`.

use std::hint::black_box;
use criterion::{criterion_group, criterion_main, Criterion};
use lib_codec::FlatEncode;
use lib_transport::datagram::header::DatagramHeader;
use lib_transport::datagram::{DatagramFlags, DatagramHeaderFlat, DatagramType, DatagramWireFlat};
use lib_protocol::{Identity, Slot, Ssrc};

fn hand_sample() -> DatagramHeader {
    DatagramHeader {
        typ: DatagramType::Voice,
        flags: DatagramFlags::KEYFRAME | DatagramFlags::FRAGMENT,
        identity: Identity(Ssrc(0x01020304), Slot(0x0506)),
        sequence: 0x0A0B0C0D,
        timestamp: 0x11223344,
    }
}

fn flat_sample() -> DatagramHeaderFlat {
    DatagramHeaderFlat {
        typ: DatagramType::Voice,
        flags: DatagramFlags::KEYFRAME | DatagramFlags::FRAGMENT,
        identity: Identity(Ssrc(0x01020304), Slot(0x0506)),
        sequence: 0x0A0B0C0D,
        timestamp: 0x11223344,
    }
}

#[test]
fn bench_projection_matches_hand_header_bytes() {
    let hand = hand_sample();
    let flat = flat_sample();
    assert_eq!(flat.to_bytes(), hand.to_bytes(), "projection to_bytes must equal hand header bytes (16)");
    let back = DatagramHeaderFlat::from_bytes(&hand.to_bytes()).expect("flat decode header");
    assert_eq!(back, flat);
}

fn bench_manual_encode(c: &mut Criterion) {
    let h = hand_sample();
    c.bench_function("datagram_header_manual_encode", |b| {
        b.iter(|| black_box(h.to_bytes()))
    });
}

fn bench_projection_encode(c: &mut Criterion) {
    let flat = flat_sample();
    c.bench_function("datagram_header_projection_encode", |b| {
        b.iter(|| black_box(flat.to_bytes()))
    });
}

fn bench_manual_decode(c: &mut Criterion) {
    let raw = hand_sample().to_bytes();
    c.bench_function("datagram_header_manual_decode", |b| {
        b.iter(|| black_box(DatagramHeader::from_bytes(&raw)))
    });
}

fn bench_projection_decode(c: &mut Criterion) {
    let raw = hand_sample().to_bytes();
    c.bench_function("datagram_header_projection_decode", |b| {
        b.iter(|| black_box(DatagramHeaderFlat::from_bytes(&raw)))
    });
}

fn bench_source_encode_with_payload(c: &mut Criterion) {
    let flat = flat_sample();
    let wire = DatagramWireFlat::new(&flat, bytes::Bytes::from_static(b"hello voice payload"));
    c.bench_function("datagram_wire_encode_header_plus_payload", |b| {
        b.iter(|| {
            let mut w = lib_codec::Writer::new();
            wire.flat_encode(&mut w).unwrap();
            black_box(w.into_bytes());
        })
    });
}

criterion_group!(benches, bench_manual_encode, bench_projection_encode, bench_manual_decode, bench_projection_decode, bench_source_encode_with_payload);
criterion_main!(benches);
