//! Миграционный оракул (§10a): новый кодек обязан писать те же байты, что текущий
//! `rmp-serde`, и читать его вывод. Плюс codec-level self-test с литеральными байтами.

use bytes::Bytes;
use lib_codec::MessagePack;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, MessagePack)]
struct Shadow {
    u8_: u8,
    u16_: u16,
    u32_: u32,
    u64_: u64,
    i8_: i8,
    i16_: i16,
    i32_: i32,
    i64_: i64,
    flag: bool,
    opt: Option<u32>,
    text: String,
    blob: Bytes,
    list: Vec<u16>,
    nested: Option<Vec<Option<i32>>>,
}

fn base() -> Shadow {
    Shadow {
        u8_: 0, u16_: 0, u32_: 0, u64_: 0, i8_: 0, i16_: 0, i32_: 0, i64_: 0,
        flag: false, opt: None, text: String::new(), blob: Bytes::new(), list: vec![], nested: None,
    }
}

fn assert_equivalent(s: &Shadow) {
    let old = rmp_serde::to_vec(s).expect("old encode");
    let new = s.encode_to_bytes().expect("new encode");
    assert_eq!(&old[..], &new[..], "byte mismatch for {s:?}");
    let from_old = Shadow::decode(Bytes::from(old.clone())).expect("new decodes old bytes");
    assert_eq!(&from_old, s);
    let from_new: Shadow = rmp_serde::from_slice(&new).expect("old decodes new bytes");
    assert_eq!(&from_new, s);
}

#[test]
fn unsigned_boundaries() {
    for v in [0u64, 1, 127, 128, 255, 256, 65_535, 65_536, u32::MAX as u64, u32::MAX as u64 + 1, u64::MAX] {
        assert_equivalent(&Shadow {
            u8_: v.min(u8::MAX as u64) as u8,
            u16_: v.min(u16::MAX as u64) as u16,
            u32_: v.min(u32::MAX as u64) as u32,
            u64_: v,
            ..base()
        });
    }
}

#[test]
fn signed_boundaries() {
    let vals: [i64; 21] = [
        i64::MIN, i32::MIN as i64 - 1, i32::MIN as i64, i16::MIN as i64 - 1, i16::MIN as i64,
        -129, -128, -33, -32, -1, 0, 1, 127, 128, 255, 256, 32_767, 32_768, i32::MAX as i64,
        i32::MAX as i64 + 1, i64::MAX,
    ];
    for v in vals {
        assert_equivalent(&Shadow {
            i8_: v.clamp(i8::MIN as i64, i8::MAX as i64) as i8,
            i16_: v.clamp(i16::MIN as i64, i16::MAX as i64) as i16,
            i32_: v.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            i64_: v,
            ..base()
        });
    }
}

#[test]
fn length_tag_transitions() {
    for n in [0usize, 1, 15, 16, 31, 32, 255, 256, 65_535, 65_536] {
        assert_equivalent(&Shadow { text: "я".repeat(n / 2) + &"x".repeat(n % 2), ..base() });
        assert_equivalent(&Shadow { blob: Bytes::from(vec![0xAB; n]), ..base() });
    }
    for n in [0usize, 15, 16, 65_535, 65_536] {
        assert_equivalent(&Shadow { list: (0..n).map(|i| i as u16).collect(), ..base() });
    }
}

#[test]
fn options_flags_and_nesting() {
    assert_equivalent(&Shadow { flag: true, opt: Some(0), ..base() });
    assert_equivalent(&Shadow { opt: Some(u32::MAX), nested: Some(vec![None, Some(-1), Some(i32::MAX)]), ..base() });
    assert_equivalent(&Shadow { nested: Some(vec![]), ..base() });
    assert_equivalent(&Shadow { text: "мульти 🦀 byte".into(), blob: Bytes::from_static(&[0xff, 0xfe, 0x00]), ..base() });
}

// ---- codec-level self-test: ожидаемые байты написаны литерально, не из генератора ----

#[derive(Debug, Clone, PartialEq, MessagePack)]
struct Golden {
    id: u64,
    delta: i32,
    note: Option<String>,
    raw: Bytes,
    items: Vec<u8>,
    on: bool,
}

#[test]
fn self_test_literal_bytes() {
    let g = Golden {
        id: 300,                      // cd 01 2c        (uint16)
        delta: -33,                   // d0 df           (int8, вне negative fixint)
        note: Some("hi".into()),      // a2 68 69        (fixstr)
        raw: Bytes::from_static(&[1, 2]), // c4 02 01 02 (bin8)
        items: vec![1, 200],          // 92 01 cc c8     (array + fixint + uint8)
        on: true,                     // c3
    };
    let expected: &[u8] = &[
        0x96, 0xcd, 0x01, 0x2c, 0xd0, 0xdf, 0xa2, 0x68, 0x69, 0xc4, 0x02, 0x01, 0x02, 0x92, 0x01, 0xcc, 0xc8, 0xc3,
    ];
    assert_eq!(&g.encode_to_bytes().unwrap()[..], expected);
    assert_eq!(Golden::decode(Bytes::from_static(expected)).unwrap(), g);
}
