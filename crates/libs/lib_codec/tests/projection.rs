use bytes::Bytes;
use lib_codec::{MessagePack, WireDecode, WireErrorKind};

#[derive(Debug, Clone, PartialEq, MessagePack)]
pub struct Env<T> {
    pub request_id: u64,
    pub ts: i64,
    pub version: u16,
    pub kind: u16,
    pub payload: T,
}

#[derive(Debug, Clone, PartialEq, MessagePack)]
pub struct Body {
    pub text: String,
    pub n: Vec<u8>,
}

/// Префиксная проекция: первые четыре поля.
#[derive(Debug, Clone, Copy, PartialEq, MessagePack)]
#[messagepack(of = Env)]
pub struct Header {
    pub request_id: u64,
    pub ts: i64,
    pub version: u16,
    pub kind: u16,
}

/// Разреженная проекция, порядок объявления отличается от порядка в байтах.
#[derive(Debug, Clone, Copy, PartialEq, MessagePack)]
#[messagepack(of = Env)]
pub struct Route {
    pub kind: u16,
    pub request_id: u64,
}

/// Полный вид с raw-payload.
#[derive(Debug, Clone, PartialEq, MessagePack)]
#[messagepack(of = Env)]
pub struct EnvBytes {
    pub request_id: u64,
    pub ts: i64,
    pub version: u16,
    pub kind: u16,
    #[messagepack(raw)]
    pub payload: Bytes,
}

fn sample() -> (Env<Body>, Bytes) {
    let e = Env {
        request_id: 70_000,
        ts: -3,
        version: 1,
        kind: 300,
        payload: Body { text: "привет".into(), n: vec![1, 2, 200] },
    };
    let b = e.encode_to_bytes().unwrap();
    (e, b)
}

#[test]
fn generic_source_roundtrips() {
    let (e, bytes) = sample();
    assert_eq!(Env::<Body>::decode(bytes).unwrap(), e);
}

#[test]
fn prefix_projection_matches_full_and_reports_suffix_offset() {
    let (e, bytes) = sample();
    let h = Header::decode(bytes.clone()).unwrap();
    assert_eq!((h.request_id, h.ts, h.version, h.kind), (e.request_id, e.ts, e.version, e.kind));
    let (_, off) = Header::decode_prefix(&bytes).unwrap();
    // непрочитанный суффикс — ровно закодированный payload
    assert_eq!(&bytes[off..], &e.payload.encode_to_bytes().unwrap()[..]);
}

#[test]
fn sparse_projection_in_any_declaration_order() {
    let (e, bytes) = sample();
    let r = Route::decode(bytes).unwrap();
    assert_eq!((r.kind, r.request_id), (e.kind, e.request_id));
}

#[test]
fn raw_full_view_preserves_payload_range_and_is_zero_copy() {
    let (e, bytes) = sample();
    let v = EnvBytes::decode(bytes.clone()).unwrap();
    assert_eq!(&v.payload[..], &e.payload.encode_to_bytes().unwrap()[..], "raw = закодированное значение без bin-обёртки");
    let range = bytes.as_ptr() as usize..bytes.as_ptr() as usize + bytes.len();
    assert!(range.contains(&(v.payload.as_ptr() as usize)));
    // payload можно декодировать независимо
    assert_eq!(Body::decode(v.payload).unwrap(), e.payload);
}

#[test]
fn completeness_and_trailing_policy() {
    let (_, bytes) = sample();
    const { assert!(!Header::COMPLETE && !Route::COMPLETE && EnvBytes::COMPLETE) };
    // частичная проекция не проверяет суффикс
    let mut extra = bytes.to_vec();
    extra.push(0xc0);
    assert!(Header::decode(extra.clone().into()).is_ok());
    // полный вид: хвост запрещён
    assert!(EnvBytes::decode(extra.into()).is_err());
}

#[test]
fn truncation_and_bad_arity_are_rejected() {
    let (_, bytes) = sample();
    // все усечения внутри выбранного префикса отвергаются
    let (_, off) = Header::decode_prefix(&bytes).unwrap();
    for cut in 0..off {
        assert!(Header::decode(bytes.slice(..cut)).is_err(), "cut {cut}");
    }
    // массив короче пути до последнего выбранного поля
    let short = Bytes::from_static(&[0x93, 1, 2, 3]);
    let err = Header::decode(short).unwrap_err();
    assert!(matches!(err.kind, WireErrorKind::LengthMismatch { .. }));
    // full view требует точной арности источника
    assert!(EnvBytes::decode(Bytes::from_static(&[0x96, 1, 2, 3, 4, 5, 6])).is_err());
}

#[test]
fn skip_value_traverses_unselected_variable_width_fields() {
    // Route пропускает ts (отрицательный int8-формат), version и т.д. и payload не трогает
    let e = Env { request_id: 1, ts: i64::MIN, version: 65_535, kind: 7, payload: Body { text: "x".repeat(300), n: vec![] } };
    let r = Route::decode(e.encode_to_bytes().unwrap()).unwrap();
    assert_eq!((r.kind, r.request_id), (7, 1));
}
