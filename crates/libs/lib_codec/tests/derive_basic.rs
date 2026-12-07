use bytes::Bytes;
use lib_codec::{MessagePack, ValidationError, WireModel};

#[derive(Debug, Clone, Default, PartialEq, MessagePack)]
pub struct Basic {
    pub a: u8,
    pub b: i64,
    pub c: Option<u32>,
    pub d: String,
    pub e: Bytes,
    pub f: Vec<u16>,
    pub g: bool,
}

fn basic_cases() -> Vec<Basic> {
    vec![Basic {
        a: 255,
        b: -200,
        c: Some(70_000),
        d: "héllo".into(),
        e: Bytes::from_static(b"\x00\xff"),
        f: vec![0, 127, 128, 65535],
        g: true,
    }]
}

#[derive(Debug, Clone, PartialEq, MessagePack)]
#[messagepack(test_cases = ranged_cases, name = "ranged", version = 3)]
pub struct Ranged {
    #[messagepack(range = 1..=100)]
    pub volume: u8,
    #[messagepack(values = [8000, 16000, 48000])]
    pub rate: u32,
    #[messagepack(max_bytes = 4)]
    pub tag: Bytes,
    #[messagepack(default)]
    pub extra: u8,
}

fn ranged_cases() -> Vec<Ranged> {
    vec![Ranged { volume: 1, rate: 48000, tag: Bytes::from_static(b"abcd"), extra: 9 }]
}

#[derive(Debug)]
pub struct PeriodError;
impl ValidationError for PeriodError {
    fn code(&self) -> &'static str { "period.order" }
}

fn validate_period(start: &u64, end: &u64) -> Result<(), PeriodError> {
    if start > end { Err(PeriodError) } else { Ok(()) }
}

#[derive(Debug, Clone, PartialEq, MessagePack)]
#[messagepack(validate = validate_period(start, end), test_cases = period_cases)]
pub struct Period {
    pub start: u64,
    pub end: u64,
}
fn period_cases() -> Vec<Period> { vec![Period { start: 1, end: 2 }] }

#[test]
fn schema_metadata() {
    assert_eq!(Ranged::SCHEMA.name, "ranged");
    assert_eq!(Ranged::SCHEMA.version, 3);
    assert!(Ranged::SCHEMA.fields[3].has_default);
    assert_eq!(Basic::SCHEMA.name, "basic");
}

#[test]
fn range_values_limits_enforced_both_directions() {
    let ok = Ranged { volume: 100, rate: 8000, tag: Bytes::new(), extra: 0 };
    assert!(ok.encode_to_bytes().is_ok());
    let bad = Ranged { volume: 101, ..ok.clone() };
    assert!(bad.encode_to_bytes().is_err());
    let bad = Ranged { rate: 44100, ..ok.clone() };
    assert!(bad.encode_to_bytes().is_err());
    let bad = Ranged { tag: Bytes::from_static(b"toolong"), ..ok.clone() };
    assert!(bad.encode_to_bytes().is_err());
    // decode: обходим проверку энкодера, пишем байты вручную
    let mut raw = vec![0x94, 101, 0xcd, 0x1f, 0x40, 0xc4, 0, 0];
    assert!(Ranged::decode(raw.clone().into()).is_err());
    raw[1] = 100;
    assert!(Ranged::decode(raw.into()).is_ok());
}

#[test]
fn trailing_default_field_may_be_absent_but_extra_rejected() {
    // 3 элемента вместо 4: `extra` берётся из default
    let r = Ranged::decode(Bytes::from_static(&[0x93, 5, 0xcd, 0x1f, 0x40, 0xc4, 0])).unwrap();
    assert_eq!(r.extra, 0);
    // 2 элемента: не хватает обязательного
    assert!(Ranged::decode(Bytes::from_static(&[0x92, 5, 0xcd, 0x1f, 0x40])).is_err());
    // 5 элементов: лишнее без ignore_extra — ошибка
    assert!(Ranged::decode(Bytes::from_static(&[0x95, 5, 0xcd, 0x1f, 0x40, 0xc4, 0, 1, 2])).is_err());
}

#[test]
fn validate_hook_both_directions() {
    assert!(Period { start: 5, end: 1 }.encode_to_bytes().is_err());
    let err = Period::decode(Bytes::from_static(&[0x92, 5, 1])).unwrap_err();
    assert_eq!(err.kind, lib_codec::WireErrorKind::Validation("period.order"));
}

#[test]
fn decoder_accepts_any_integer_width_encoder_writes_minimal() {
    // a=5 как uint16 (0xcd 00 05) — валидно; повторное кодирование — минимальное
    let wide = Bytes::from_static(&[0x97, 0xcd, 0, 5, 0xd3, 0, 0, 0, 0, 0, 0, 0, 1, 0xc0, 0xa0, 0xc4, 0, 0x90, 0xc2]);
    let m = Basic::decode(wide).unwrap();
    assert_eq!((m.a, m.b), (5, 1));
    assert_eq!(&m.encode_to_bytes().unwrap()[..3], &[0x97, 5, 1]);
}

#[test]
fn u64_above_i64_max_is_rejected_not_wrapped() {
    let raw = Bytes::from_static(&[0x97, 1, 0xcf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xc0, 0xa0, 0xc4, 0, 0x90, 0xc2]);
    assert!(Basic::decode(raw).is_err());
}

#[test]
fn bytes_field_shares_input_allocation() {
    let m = basic_cases().remove(0);
    let frame = m.encode_to_bytes().unwrap();
    let decoded = Basic::decode(frame.clone()).unwrap();
    let range = frame.as_ptr() as usize..frame.as_ptr() as usize + frame.len();
    assert!(range.contains(&(decoded.e.as_ptr() as usize)), "Bytes must be a slice of the frame");
}

#[test]
fn encode_into_appends_without_clearing() {
    let mut buf = bytes::BytesMut::from(&b"xx"[..]);
    Period { start: 1, end: 2 }.encode_into(&mut buf).unwrap();
    assert_eq!(&buf[..], &[b'x', b'x', 0x92, 1, 2]);
}

// Регрессия: при `ignore_extra` лишние значения пропускаются ПОСЛЕ чтения известных полей.
#[derive(Debug, Clone, PartialEq, MessagePack)]
#[messagepack(ignore_extra)]
struct Evolving {
    a: u8,
    b: String,
}

#[test]
fn ignore_extra_reads_known_fields_first_then_skips_unknown_future_fields() {
    // [1, "x", {"future": [1, 2, 3]}, 0xc0] — две неизвестные хвостовые записи
    let raw = Bytes::from_static(&[
        0x94, 0x01, 0xa1, b'x', 0x81, 0xa6, b'f', b'u', b't', b'u', b'r', b'e', 0x93, 1, 2, 3, 0xc0,
    ]);
    assert_eq!(Evolving::decode(raw).unwrap(), Evolving { a: 1, b: "x".into() });
    // без `ignore_extra` тот же вход отвергается (см. Ranged: лишние поля — ошибка)
    assert!(Ranged::decode(Bytes::from_static(&[0x95, 5, 0xcd, 0x1f, 0x40, 0xc4, 0, 1, 2])).is_err());
}

// `transparent`: newtype кодируется как внутреннее значение (как у serde).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, MessagePack)]
#[messagepack(transparent)]
struct Ssrc(u32);

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, MessagePack)]
struct Identity(Ssrc, u16);

#[test]
fn transparent_newtype_and_tuple_struct_match_serde() {
    for v in [Ssrc(0), Ssrc(127), Ssrc(128), Ssrc(u32::MAX)] {
        let old = rmp_serde::to_vec(&v).unwrap();
        assert_eq!(&old[..], &v.encode_to_bytes().unwrap()[..]);
        assert_eq!(Ssrc::decode(Bytes::from(old)).unwrap(), v);
    }
    let id = Identity(Ssrc(70_000), 3);
    let old = rmp_serde::to_vec(&id).unwrap();
    assert_eq!(&old[..], &id.encode_to_bytes().unwrap()[..]);
    assert_eq!(Identity::decode(Bytes::from(old)).unwrap(), id);
}
