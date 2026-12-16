//! Flat-режим: сырые байты, fixed-width LE, без тегов, без varint.
//!
//! Проверяет C2 gate: derive-путь (`#[codec(flat)]`) байт-в-байт совпадает
//! с ручным LE-энкодером; `const LEN` для all-fixed-width; усечения отвергаются.

use bytes::Bytes;
use lib_codec::{Codec, FlatDecode, FlatEncode, FlatModel, Reader, WireErrorKind, Writer};

// 5 байт: u8 + u16 + u16 — тот же профиль, что планировался под FrameHeader,
// но это приватный тестовый тип, а не публичный orphan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Codec)]
#[codec(flat)]
pub struct Flat5 {
    pub version: u8,
    pub service: u16,
    pub kind: u16,
}

fn flat5_cases() -> Vec<Flat5> {
    vec![
        Flat5 { version: 1, service: 0, kind: 0 },
        Flat5 { version: 2, service: 300, kind: 0x01FF },
        Flat5 { version: 255, service: 65535, kind: 65535 },
    ]
}

/// Ручной энкодер — независимый оракул (gate: байт-в-байт).
fn encode_manual(v: &Flat5) -> [u8; 5] {
    let mut out = [0u8; 5];
    out[0] = v.version;
    out[1..3].copy_from_slice(&v.service.to_le_bytes());
    out[3..5].copy_from_slice(&v.kind.to_le_bytes());
    out
}

#[test]
fn flat_derive_matches_manual_le_bytes() {
    for v in flat5_cases() {
        let mut w = Writer::new();
        v.flat_encode(&mut w).expect("flat encode");
        let bytes = w.into_bytes();
        assert_eq!(bytes.as_ref(), &encode_manual(&v)[..], "flat bytes differ from manual LE");
    }
}

#[test]
fn flat_roundtrip_is_stable() {
    for v in flat5_cases() {
        let mut w = Writer::new();
        v.flat_encode(&mut w).expect("flat encode");
        let bytes = w.into_bytes();
        let mut r = Reader::new(&bytes);
        let back = Flat5::flat_decode(&mut r).expect("flat decode");
        assert_eq!(back, v);
        // re-encode совпадает
        let mut w2 = Writer::new();
        back.flat_encode(&mut w2).expect("re-encode");
        assert_eq!(w2.into_bytes().as_ref(), bytes.as_ref());
    }
}

#[test]
fn flat_const_len_is_five_and_compile_time_assert() {
    const _: () = assert!(Flat5::LEN == 5, "Flat5 must be 5 bytes fixed");
    assert_eq!(<Flat5 as FlatModel>::LEN, 5);
}

#[test]
#[test]
fn flat_truncations_are_rejected() {
    let full = encode_manual(&flat5_cases()[0]);
    let full: Bytes = Bytes::copy_from_slice(&full[..]);
    for cut in 0..full.len() {
        let short = full.slice(..cut);
        let mut r = Reader::new(&short);
        let err = Flat5::flat_decode(&mut r).unwrap_err();
        assert!(matches!(err.kind, WireErrorKind::UnexpectedEof));
    }
}
