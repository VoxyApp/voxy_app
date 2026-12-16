//! Flat-режим: сырые байты, fixed-width LE, без тегов, без varint.
//!
//! Проверяет C2 gate: derive-путь (`#[codec(flat)]`) байт-в-байт совпадает
//! с ручным LE-энкодером; `const LEN` для all-fixed-width; усечения отвергаются.

use bytes::Bytes;
use lib_codec::{Codec, FlatDecode, FlatEncode, FlatModel, Reader, WireErrorKind, Writer};

// 5 байт: u8 + u16 + u16 — тот же профиль, что планировался под FrameHeader,
// но это приватный тестовый тип, а не публичный orphan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Codec)]
#[codec(flat, test_cases = flat5_cases)]
pub struct Flat5 {
    pub version: u8,
    pub service: u16,
    pub kind: u16,
}

// Составная flat-структура с вложенным фиксированным типом (Flat5 как поле).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Codec)]
#[codec(flat)]
pub struct FlatComposite {
    pub inner: Flat5,
    pub tag: u8,
}

// Flat-структура с #[codec(rest)] на Bytes.
#[derive(Debug, Clone, PartialEq, Eq, Codec)]
#[codec(flat)]
pub struct FlatWithRestBytes {
    pub version: u8,
    #[codec(rest)]
    pub payload: Bytes,
}

// Flat-структура с #[codec(rest)] на Bytes.

// Source для проекции: 5 полей fixed-width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Codec)]
#[codec(flat, name = "proj_source")]
pub struct ProjSource {
    pub typ: u8,
    pub flags: u8,
    pub a: u32,
    pub b: u32,
    pub c: u32,
}

// Плотная префиксная проекция: первые 3 поля ProjSource (typ, flags, a).
// to_bytes/from_bytes пишутся по OFFSET/LEN источника; порядок полей не важен.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Codec)]
#[codec(flat, of = ProjSource)]
pub struct ProjPrefix {
    pub typ: u8,
    pub flags: u8,
    pub a: u32,
}

// Перетасованная проекция: поля объявлены в обратном порядке (c, a, typ).
// to_bytes кладёт каждое поле на его OFFSET в источнике: c на 10..14, a на 2..6, typ на 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Codec)]
#[codec(flat, of = ProjSource)]
pub struct ProjShuffled {
    pub c: u32,
    pub a: u32,
    pub typ: u8,
}

// Разреженная проекция: typ + c (не подряд). to_bytes пишет по OFFSET, дыры остаются нулями.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Codec)]
#[codec(flat, of = ProjSource)]
pub struct ProjSparse {
    pub typ: u8,
    pub c: u32,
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

#[test]
fn flat_composite_roundtrip() {
    let v = FlatComposite { inner: Flat5 { version: 7, service: 0x1234, kind: 0x5678 }, tag: 0xAB };
    let bytes = v.flat_to_bytes();
    assert_eq!(bytes.len(), FlatComposite::LEN);
    let back = FlatComposite::flat_from_bytes(&bytes).expect("flat composite decode");
    assert_eq!(back, v);
}

#[test]
fn flat_sparse_projection_from_bytes_only() {
    let src = ProjSource { typ: 0x11, flags: 0x22, a: 0x03040506, b: 0x10203040, c: 0x50607080 };
    let sparse = ProjSparse { typ: src.typ, c: src.c };
    let mut w = Writer::new();
    src.flat_encode(&mut w).expect("encode source");
    let src_bytes = w.into_bytes();
    let sparse_back = ProjSparse::from_bytes(&src_bytes).expect("sparse from_bytes");
    assert_eq!(sparse_back.typ, src.typ);
    assert_eq!(sparse_back.c, src.c);
    assert_eq!(ProjSparse::MIN_LEN, 14);
}

#[test]
fn flat_rest_bytes_roundtrip() {
    let payload = Bytes::copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    let v = FlatWithRestBytes { version: 0x01, payload: payload.clone() };
    let mut w = Writer::new();
    v.flat_encode(&mut w).expect("flat encode rest-bytes");
    let bytes = w.into_bytes();
    let mut r = Reader::new(&bytes);
    let back = FlatWithRestBytes::flat_decode(&mut r).expect("flat decode rest-bytes");
    assert_eq!(back.version, v.version);
    assert_eq!(back.payload, payload);
}

#[test]
fn flat_shuffled_projection_to_bytes_matches_source_offsets() {
    // c(10..14)=0x50607080, a(2..6)=0x03040506, typ(0)=0x11; дыры flags/b — 0.
    let src = ProjSource { typ: 0x11, flags: 0x22, a: 0x03040506, b: 0x10203040, c: 0x50607080 };
    let shuffled = ProjShuffled { c: src.c, a: src.a, typ: src.typ };
    let bytes = shuffled.to_bytes();
    assert_eq!(bytes.len(), ProjShuffled::MIN_LEN);
    assert_eq!(bytes[0], 0x11);
    assert_eq!(bytes[1], 0x00, "flags gap must be zero");
    assert_eq!(&bytes[2..6], &src.a.to_le_bytes());
    assert_eq!(&bytes[6..10], &[0u8; 4], "b gap must be zero");
    assert_eq!(&bytes[10..14], &src.c.to_le_bytes());
    let back = ProjShuffled::from_bytes(&bytes).expect("shuffled from_bytes");
    assert_eq!(back, shuffled);
}

#[test]
fn flat_sparse_projection_to_bytes_zeros_in_gaps() {
    let src = ProjSource { typ: 0x11, flags: 0x22, a: 0x03040506, b: 0x10203040, c: 0x50607080 };
    let sparse = ProjSparse { typ: src.typ, c: src.c };
    let bytes = sparse.to_bytes();
    // typ на 0, c на 10..14; байты 1..10 — нули (невыбранные поля).
    let expected = [0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x70, 0x60, 0x50];
    assert_eq!(bytes, expected);
    assert_eq!(bytes.len(), ProjSparse::MIN_LEN);
    let back = ProjSparse::from_bytes(&bytes).expect("sparse from_bytes");
    assert_eq!(back, sparse);
}

#[test]
fn flat_prefix_projection_to_bytes_and_from_bytes() {
    let src = ProjSource { typ: 0x11, flags: 0x22, a: 0x03040506, b: 0x10203040, c: 0x50607080 };
    let prefix = ProjPrefix { typ: src.typ, flags: src.flags, a: src.a };
    let bytes = prefix.to_bytes();
    assert_eq!(bytes.len(), ProjPrefix::MIN_LEN);
    let mut w = Writer::new();
    src.flat_encode(&mut w).expect("encode source");
    let src_bytes = w.into_bytes();
    assert_eq!(&bytes[..], &src_bytes.as_ref()[..ProjPrefix::MIN_LEN]);
    let back = ProjPrefix::from_bytes(&bytes).expect("prefix from_bytes");
    assert_eq!(back, prefix);
}
