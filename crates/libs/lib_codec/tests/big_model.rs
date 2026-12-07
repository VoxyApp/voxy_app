//! Большая модель: вложенные модели из разных модулей, три представления enum,
//! все формы вариантов, атрибуты в разных сочетаниях и порядке, dispatch-конверт,
//! проекции, byte-view, контекст и validate.

use bytes::Bytes;
use lib_codec::{
    Dispatch, FieldCodec, MessagePack, Reader, ValidationError, WireDecode, WireEncode, WireErrorKind, WireModel,
    WireResult, Writer,
};

// ---------------------------------------------------------------------------------------------
// «Определено в другом месте»: свои атрибуты применяются и при использовании внутри других моделей
// ---------------------------------------------------------------------------------------------
mod other {
    use super::*;

    #[derive(Debug, Clone, PartialEq, MessagePack)]
    #[messagepack(test_cases = model_b_cases)]
    pub struct ModelB {
        #[messagepack(range = 1..=10)]
        pub level: u8,
        #[messagepack(max_bytes = 8)]
        pub tag: Bytes,
        #[messagepack(default)]
        pub extra: Option<u16>,
    }

    pub fn model_b_cases() -> Vec<ModelB> {
        vec![
            ModelB { level: 1, tag: Bytes::new(), extra: None },
            ModelB { level: 10, tag: Bytes::from_static(b"12345678"), extra: Some(300) },
        ]
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, MessagePack)]
    #[messagepack(enum_repr = EnumRepr::Integer, discriminant = Discriminant::U8, test_cases = enum_b_cases)]
    pub enum EnumB {
        X = 1,
        Y = 2,
        Z = 200,
    }

    pub fn enum_b_cases() -> Vec<EnumB> {
        vec![EnumB::X, EnumB::Y, EnumB::Z]
    }
}
use other::{EnumB, ModelB};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stamp(pub i64);

/// Адаптер в стиле serde_with: Stamp ↔ i64 микросекунды.
pub struct MicrosCodec;
impl FieldCodec<Stamp> for MicrosCodec {
    fn encode(v: &Stamp, w: &mut Writer) -> WireResult<()> {
        w.write_i64(v.0);
        Ok(())
    }
    fn decode(r: &mut Reader<'_>) -> WireResult<Stamp> {
        r.read_i64().map(Stamp)
    }
}

fn default_name() -> String {
    "anonymous".into()
}

#[derive(Debug, Clone, PartialEq, MessagePack)]
#[messagepack(test_cases = model_d_cases)]
pub struct ModelD {
    // порядок и сочетание атрибутов отличаются от соседних моделей
    #[messagepack(values = [8000, 16000, 48000])]
    pub rate: u32,
    #[messagepack(with = MicrosCodec)]
    pub at: Stamp,
    #[messagepack(max_len = 3)]
    pub list: Vec<u8>,
    #[messagepack(default = "default_name")]
    pub name: String,
}

fn model_d_cases() -> Vec<ModelD> {
    vec![
        ModelD { rate: 8000, at: Stamp(-5), list: vec![], name: "a".into() },
        ModelD { rate: 48000, at: Stamp(1_764_000_000_123_456), list: vec![1, 2, 3], name: "bb".into() },
    ]
}

// ---------------------------------------------------------------------------------------------
// EnumA: unit / newtype / struct-вариант с вложенными моделью и enum — три представления
// ---------------------------------------------------------------------------------------------
#[derive(Debug, Clone, PartialEq, MessagePack)]
#[messagepack(enum_repr = EnumRepr::TaggedArray, test_cases = enum_a_cases, name = "enum_a")]
pub enum EnumA {
    #[messagepack(tag = 0)]
    ModelA,
    #[messagepack(tag = 1)]
    ModelB(ModelB),
    #[messagepack(tag = 2)]
    ModelC {
        field1: u32,
        model_d: ModelD,
        other_enum: EnumB,
        #[messagepack(default)]
        trailing: Option<u8>,
    },
}

fn enum_a_cases() -> Vec<EnumA> {
    let mut out = vec![EnumA::ModelA];
    out.extend(other::model_b_cases().into_iter().map(EnumA::ModelB));
    for d in model_d_cases() {
        for e in other::enum_b_cases() {
            out.push(EnumA::ModelC { field1: 70_000, model_d: d.clone(), other_enum: e, trailing: Some(9) });
        }
    }
    out
}

/// Те же формы в режиме совместимости с serde (`{"Имя": значение}`).
#[derive(Debug, Clone, PartialEq, MessagePack, serde::Serialize, serde::Deserialize)]
#[messagepack(enum_repr = EnumRepr::NameMap, test_cases = nm_cases)]
pub enum Nm {
    Nothing,
    One(u32),
    Pair(u8, String),
    Rec {
        a: u8,
        #[messagepack(default)]
        #[serde(default)]
        b: Option<u8>,
    },
    Empty {},
    Nested(Box<Nm>),
}

fn nm_cases() -> Vec<Nm> {
    vec![
        Nm::Nothing,
        Nm::One(u32::MAX),
        Nm::Pair(255, "ячейка".into()),
        Nm::Rec { a: 1, b: None },
        Nm::Rec { a: 200, b: Some(7) },
        Nm::Empty {},
        Nm::Nested(Box::new(Nm::Pair(1, String::new()))),
    ]
}

// ---------------------------------------------------------------------------------------------
// Большая модель: всё вместе
// ---------------------------------------------------------------------------------------------
#[derive(Debug, PartialEq)]
pub struct EverythingError(&'static str);
impl ValidationError for EverythingError {
    fn code(&self) -> &'static str {
        self.0
    }
}

fn check_everything(m: &Everything, id: &u64) -> Result<(), EverythingError> {
    if *id == 0 {
        return Err(EverythingError("everything.id_zero"));
    }
    if m.history.len() as i64 > i64::from(m.score) + 4 {
        return Err(EverythingError("everything.history_vs_score"));
    }
    Ok(())
}

fn default_extra() -> u16 {
    42
}

#[derive(Debug, Clone, PartialEq, MessagePack)]
#[messagepack(
    name = "everything",
    version = 7,
    test_cases = everything_cases,
    validate = check_everything(self, id),
)]
pub struct Everything {
    pub id: u64,
    pub b: ModelB,
    pub a: EnumA,
    #[messagepack(max_len = 4)]
    pub history: Vec<EnumA>,
    pub maybe: Option<EnumB>,
    pub nm: Nm,
    #[messagepack(range = ..=100)]
    pub score: i32,
    #[messagepack(default)]
    pub note: Option<String>,
    #[messagepack(default = "default_extra", range = 1..)]
    pub extra: u16,
}

fn everything_cases() -> Vec<Everything> {
    let a_cases = enum_a_cases();
    vec![
        Everything {
            id: 1,
            b: other::model_b_cases().remove(0),
            a: EnumA::ModelA,
            history: vec![],
            maybe: None,
            nm: Nm::Nothing,
            score: -1,
            note: None,
            extra: 42,
        },
        Everything {
            id: u64::MAX,
            b: other::model_b_cases().remove(1),
            a: a_cases[a_cases.len() - 1].clone(),
            history: a_cases[..4].to_vec(),
            maybe: Some(EnumB::Z),
            nm: Nm::Rec { a: 9, b: Some(1) },
            score: 100,
            note: Some("заметка".into()),
            extra: u16::MAX,
        },
    ]
}

// ---------------------------------------------------------------------------------------------
// Dispatch-конверт: payload выбирается по (service, kind), без тега внутри тела
// ---------------------------------------------------------------------------------------------
#[derive(Debug, Clone, PartialEq, MessagePack)]
#[messagepack(name = "envelope", test(ty = Envelope<Cmd>, cases = envelopes))]
pub struct Envelope<T> {
    pub request_id: u64,
    pub ts: i64,
    pub version: u16,
    pub service: u16,
    pub kind: u16,
    #[messagepack(payload(service = service, kind = kind))]
    pub payload: T,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    Ping { nonce: u64 },
    Say { text: String, reply_to: Option<u64> },
}

impl Dispatch<(u16, u16)> for Cmd {
    fn key(&self) -> (u16, u16) {
        (1, match self { Cmd::Ping { .. } => 0, Cmd::Say { .. } => 1 })
    }
    fn encode_body(&self, w: &mut Writer) -> WireResult<()> {
        match self {
            Cmd::Ping { nonce } => {
                w.write_array_len(1);
                nonce.encode_wire(w)
            }
            Cmd::Say { text, reply_to } => {
                w.write_array_len(2);
                text.encode_wire(w)?;
                reply_to.encode_wire(w)
            }
        }
    }
    fn decode_body(key: (u16, u16), r: &mut Reader<'_>) -> WireResult<Self> {
        let n = r.read_array_len()?;
        match (key, n) {
            ((1, 0), 1) => Ok(Cmd::Ping { nonce: u64::decode_wire(r)? }),
            ((1, 1), 2) => Ok(Cmd::Say { text: String::decode_wire(r)?, reply_to: Option::decode_wire(r)? }),
            _ => Err(lib_codec::WireError::new(WireErrorKind::UnknownDiscriminant(u64::from(key.1)), r.position())),
        }
    }
}

fn envelopes() -> Vec<Envelope<Cmd>> {
    vec![
        Envelope { request_id: 1, ts: 0, version: 1, service: 1, kind: 0, payload: Cmd::Ping { nonce: 77 } },
        Envelope {
            request_id: 70_000,
            ts: -1,
            version: 300,
            service: 1,
            kind: 1,
            payload: Cmd::Say { text: "привет".into(), reply_to: Some(u64::MAX) },
        },
    ]
}

/// Prefix-проекция (+ автотест против источника).
#[derive(Debug, Clone, Copy, PartialEq, MessagePack)]
#[messagepack(of = Envelope, test(source = Envelope<Cmd>, cases = envelopes))]
pub struct Header {
    pub request_id: u64,
    pub ts: i64,
    pub version: u16,
    pub service: u16,
    pub kind: u16,
}

/// Sparse + порядок объявления не совпадает с порядком байт.
#[derive(Debug, Clone, Copy, PartialEq, MessagePack)]
#[messagepack(of = Envelope, test(source = Envelope<Cmd>, cases = envelopes))]
pub struct Route {
    pub kind: u16,
    pub request_id: u64,
}

/// Полный вид с raw-payload и записью в порядке источника.
#[derive(Debug, Clone, PartialEq, MessagePack)]
#[messagepack(of = Envelope, encode_as_full)]
pub struct EnvFull {
    pub request_id: u64,
    pub ts: i64,
    pub version: u16,
    pub service: u16,
    pub kind: u16,
    #[messagepack(raw)]
    pub payload: Bytes,
}

/// То же, но поля объявлены вперемешку: запись всё равно идёт в порядке источника.
#[derive(Debug, Clone, PartialEq, MessagePack)]
#[messagepack(of = Envelope, encode_as_full)]
pub struct EnvShuffled {
    #[messagepack(raw)]
    pub payload: Bytes,
    pub kind: u16,
    pub request_id: u64,
    pub service: u16,
    pub version: u16,
    pub ts: i64,
}

// ---------------------------------------------------------------------------------------------
// byte-view и контекст
// ---------------------------------------------------------------------------------------------
#[derive(Debug, Clone, PartialEq, MessagePack)]
pub struct FrameView {
    #[messagepack(input = ..)]
    pub whole: Bytes,
    #[messagepack(input = 0..4)]
    pub head: Bytes,
    #[messagepack(input = 2..=5)]
    pub mid: Bytes,
    #[messagepack(input = 4..)]
    pub rest: Bytes,
}

pub struct Verifier {
    pub allowed: u8,
}

#[derive(Debug)]
pub struct VerifyError;
impl ValidationError for VerifyError {
    fn code(&self) -> &'static str {
        "signed.kind_not_allowed"
    }
}

fn verify(v: &Verifier, kind: &u8) -> Result<(), VerifyError> {
    if *kind == v.allowed { Ok(()) } else { Err(VerifyError) }
}

#[derive(Debug, Clone, PartialEq, MessagePack)]
#[messagepack(context = Verifier, validate = verify(context, kind), on = Decode)]
pub struct Signed {
    pub kind: u8,
    pub body: Bytes,
}

// ---------------------------------------------------------------------------------------------
// generic с тестами на конкретных типах
// ---------------------------------------------------------------------------------------------
#[derive(Debug, Clone, PartialEq, MessagePack)]
#[messagepack(test(ty = Batch<ModelB>, cases = batch_b), test(ty = Batch<EnumB>, cases = batch_e))]
pub struct Batch<T> {
    pub seq: u64,
    pub items: Vec<T>,
}

fn batch_b() -> Vec<Batch<ModelB>> {
    vec![Batch { seq: 1, items: other::model_b_cases() }]
}
fn batch_e() -> Vec<Batch<EnumB>> {
    vec![Batch { seq: 2, items: other::enum_b_cases() }]
}

// =============================================================================================
// Тесты
// =============================================================================================

fn roundtrip<T: WireEncode + WireDecode + PartialEq + std::fmt::Debug>(v: &T) -> Bytes {
    let bytes = lib_codec::encode(v).expect("encode");
    assert_eq!(&lib_codec::decode::<T>(bytes.clone()).expect("decode"), v);
    bytes
}

#[test]
fn every_enum_a_variant_roundtrips_with_nested_models() {
    for v in enum_a_cases() {
        roundtrip(&v);
    }
}

#[test]
fn tagged_array_layout_is_tag_then_fields() {
    // ModelA → [0]
    assert_eq!(&EnumA::ModelA.encode_to_bytes().unwrap()[..], &[0x91, 0x00]);
    // ModelB(ModelB{level:3, tag:"", extra:None}) → [1, [3, bin8(0), nil]]
    let b = ModelB { level: 3, tag: Bytes::new(), extra: None };
    assert_eq!(
        &EnumA::ModelB(b).encode_to_bytes().unwrap()[..],
        &[0x92, 0x01, 0x93, 0x03, 0xc4, 0x00, 0xc0]
    );
}

#[test]
fn nested_model_attributes_apply_inside_enum_variants() {
    // range = 1..=10 на ModelB.level действует и внутри EnumA::ModelB
    let bad = EnumA::ModelB(ModelB { level: 11, tag: Bytes::new(), extra: None });
    let err = bad.encode_to_bytes().unwrap_err();
    assert_eq!(err.kind, WireErrorKind::OutOfRange);
    assert_eq!(err.field, "level");
    // max_bytes = 8 на ModelB.tag
    let bad = EnumA::ModelB(ModelB { level: 1, tag: Bytes::from_static(b"123456789"), extra: None });
    assert_eq!(bad.encode_to_bytes().unwrap_err().kind, WireErrorKind::LimitExceeded("max_bytes"));
    // values на ModelD.rate и max_len на ModelD.list — через struct-вариант ModelC
    let mut c = enum_a_cases().pop().unwrap();
    if let EnumA::ModelC { model_d, .. } = &mut c {
        model_d.rate = 44_100;
    }
    assert_eq!(c.encode_to_bytes().unwrap_err().kind, WireErrorKind::ValueNotAllowed);
}

#[test]
fn field_attributes_inside_struct_variant_are_applied_on_decode() {
    // ModelC: [2, field1, model_d, other_enum(Integer), trailing?]; портим other_enum на 99
    let ok = EnumA::ModelC {
        field1: 1,
        model_d: model_d_cases().remove(0),
        other_enum: EnumB::X,
        trailing: None,
    };
    let mut raw = ok.encode_to_bytes().unwrap().to_vec();
    let at = raw.len() - 2; // [.. other_enum=1, trailing=nil]
    assert_eq!((raw[at], raw[at + 1]), (0x01, 0xc0));
    raw[at] = 99;
    let err = EnumA::decode(raw.into()).unwrap_err();
    assert_eq!(err.kind, WireErrorKind::UnknownDiscriminant(99));
    // побеждает самая внутренняя модель: ошибку породил вложенный EnumB
    assert_eq!(err.model, "enum_b");
}

#[test]
fn trailing_default_in_variant_may_be_absent() {
    // массив короче на одно поле: [2, field1, model_d, other_enum] — trailing берётся из default
    let c = EnumA::ModelC { field1: 5, model_d: model_d_cases().remove(0), other_enum: EnumB::Y, trailing: Some(1) };
    let mut raw = c.encode_to_bytes().unwrap().to_vec();
    raw.truncate(raw.len() - 1); // убрали `trailing`
    raw[0] = 0x94; // 4 элемента вместо 5
    match EnumA::decode(raw.into()).unwrap() {
        EnumA::ModelC { field1: 5, trailing: None, other_enum: EnumB::Y, .. } => {}
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn unknown_tag_and_wrong_arity_are_rejected() {
    assert_eq!(EnumA::decode(Bytes::from_static(&[0x91, 0x09])).unwrap_err().kind, WireErrorKind::UnknownDiscriminant(9));
    assert!(EnumA::decode(Bytes::from_static(&[0x90])).is_err()); // нет тега
    assert!(EnumA::decode(Bytes::from_static(&[0x92, 0x00, 0x01])).is_err()); // unit с лишним полем
}

#[test]
fn integer_enum_layout_and_errors() {
    assert_eq!(&EnumB::Z.encode_to_bytes().unwrap()[..], &[0xcc, 200]);
    assert_eq!(&EnumB::X.encode_to_bytes().unwrap()[..], &[0x01]);
    // декодер принимает любую валидную ширину
    assert_eq!(EnumB::decode(Bytes::from_static(&[0xcd, 0x00, 0x02])).unwrap(), EnumB::Y);
    assert_eq!(EnumB::decode(Bytes::from_static(&[0x07])).unwrap_err().kind, WireErrorKind::UnknownDiscriminant(7));
}

#[test]
fn name_map_equals_rmp_serde_for_every_variant_shape() {
    for v in nm_cases() {
        let old = rmp_serde::to_vec(&v).unwrap();
        let new = v.encode_to_bytes().unwrap();
        assert_eq!(&old[..], &new[..], "layout differs for {v:?}");
        assert_eq!(Nm::decode(Bytes::from(old)).unwrap(), v);
        assert_eq!(rmp_serde::from_slice::<Nm>(&new).unwrap(), v);
    }
}

#[test]
fn name_map_struct_variant_default_and_unknown_name() {
    // {"Rec": [1]} — `b` берётся из default
    let raw = Bytes::from_static(&[0x81, 0xa3, b'R', b'e', b'c', 0x91, 0x01]);
    assert_eq!(Nm::decode(raw).unwrap(), Nm::Rec { a: 1, b: None });
    let unknown = Bytes::from_static(&[0xa3, b'N', b'o', b'p']);
    assert_eq!(Nm::decode(unknown).unwrap_err().kind, WireErrorKind::UnknownVariant);
}

#[test]
fn everything_roundtrips_and_carries_schema() {
    for v in everything_cases() {
        roundtrip(&v);
    }
    assert_eq!(Everything::SCHEMA.name, "everything");
    assert_eq!(lib_codec::payload_version::<Everything>(), 7);
    let defaults: Vec<_> = Everything::SCHEMA.fields.iter().filter(|f| f.has_default).map(|f| f.name).collect();
    assert_eq!(defaults, ["note", "extra"]);
    assert_eq!(EnumA::SCHEMA.variants.len(), 3);
    assert_eq!(EnumA::SCHEMA.variants[2].tag, Some(2));
    assert_eq!(EnumA::SCHEMA.variants[2].fields.len(), 4);
    assert_eq!(EnumB::SCHEMA.variants[2].tag, Some(200));
}

#[test]
fn everything_constraints_and_validate_in_both_directions() {
    let mut v = everything_cases().remove(0);
    v.score = 101;
    assert_eq!(v.encode_to_bytes().unwrap_err().kind, WireErrorKind::OutOfRange);
    let mut v = everything_cases().remove(0);
    v.extra = 0; // range = 1..
    assert_eq!(v.encode_to_bytes().unwrap_err().kind, WireErrorKind::OutOfRange);
    let mut v = everything_cases().remove(0);
    v.history = enum_a_cases().into_iter().take(5).collect(); // max_len = 4
    assert_eq!(v.encode_to_bytes().unwrap_err().kind, WireErrorKind::LimitExceeded("max_len"));
    // validate fail-fast: id == 0 при encode …
    let mut v = everything_cases().remove(0);
    v.id = 0;
    assert_eq!(v.encode_to_bytes().unwrap_err().kind, WireErrorKind::Validation("everything.id_zero"));
    // … и при decode: пишем валидное значение и подменяем id на 0 (первый элемент массива)
    let mut raw = everything_cases().remove(0).encode_to_bytes().unwrap().to_vec();
    raw[1] = 0;
    let err = Everything::decode(raw.into()).unwrap_err();
    assert_eq!(err.kind, WireErrorKind::Validation("everything.id_zero"));
    assert_eq!(err.model, "everything");
}

#[test]
fn everything_missing_trailing_defaults_use_declared_defaults() {
    // обрезаем два хвостовых default-поля: массив 9 → 7 элементов
    let v = everything_cases().remove(0);
    let mut raw = v.encode_to_bytes().unwrap().to_vec();
    assert_eq!(raw[0], 0x99);
    // note=nil (1 байт), extra=42 (1 байт)
    raw.truncate(raw.len() - 2);
    raw[0] = 0x97;
    let d = Everything::decode(raw.into()).unwrap();
    assert_eq!((d.note, d.extra), (None, 42));
}

#[test]
fn envelope_dispatch_roundtrip_and_header_consistency() {
    for e in envelopes() {
        roundtrip(&e);
    }
    // encode отвергает противоречивый заголовок (kind не совпадает с вариантом payload)
    let mut e = envelopes().remove(0);
    e.kind = 1;
    assert_eq!(
        e.encode_to_bytes().unwrap_err().kind,
        WireErrorKind::Custom("payload does not match header service/kind")
    );
    // тело не содержит тега варианта: [nonce], nonce=77 — минимальная форма (positive fixint)
    let bytes = envelopes().remove(0).encode_to_bytes().unwrap();
    assert_eq!(&bytes[bytes.len() - 3..], &[0x00, 0x91, 77]);
}

#[test]
fn projections_follow_source_layout() {
    for e in envelopes() {
        let bytes = e.encode_to_bytes().unwrap();
        let h = Header::decode(bytes.clone()).unwrap();
        assert_eq!((h.request_id, h.ts, h.version, h.service, h.kind), (e.request_id, e.ts, e.version, e.service, e.kind));
        let r = Route::decode(bytes.clone()).unwrap();
        assert_eq!((r.kind, r.request_id), (e.kind, e.request_id));
        let (_, off) = Header::decode_prefix(&bytes).unwrap();
        assert_eq!(&bytes[off..], &e.payload.key_body().unwrap()[..]);
    }
}

impl Cmd {
    fn key_body(&self) -> WireResult<Bytes> {
        let mut w = Writer::new();
        self.encode_body(&mut w)?;
        Ok(w.into_bytes())
    }
}

#[test]
fn encode_as_full_writes_source_order_and_raw_payload_unwrapped() {
    for e in envelopes() {
        let bytes = e.encode_to_bytes().unwrap();
        let full = EnvFull::decode(bytes.clone()).unwrap();
        assert_eq!(&full.payload[..], &e.payload.key_body().unwrap()[..]);
        assert_eq!(full.encode_to_bytes().unwrap(), bytes, "re-encoded full view equals the source bytes");
        let shuffled = EnvShuffled::decode(bytes.clone()).unwrap();
        assert_eq!(shuffled.kind, e.kind);
        assert_eq!(shuffled.encode_to_bytes().unwrap(), bytes, "shuffled declaration still writes source order");
    }
}

#[test]
fn full_view_is_exact_and_partial_ignores_suffix() {
    const { assert!(EnvFull::COMPLETE && EnvShuffled::COMPLETE && !Header::COMPLETE && !Route::COMPLETE) };
    let bytes = envelopes().remove(0).encode_to_bytes().unwrap();
    let mut extra = bytes.to_vec();
    extra.push(0xc0);
    assert!(Header::decode(extra.clone().into()).is_ok());
    assert!(EnvFull::decode(extra.into()).is_err());
}

#[test]
fn byte_view_slices_are_checked_overlapping_and_zero_copy() {
    let frame = Bytes::from_static(b"0123456789");
    let v = FrameView::decode(frame.clone()).unwrap();
    assert_eq!(&v.whole[..], b"0123456789");
    assert_eq!(&v.head[..], b"0123");
    assert_eq!(&v.mid[..], b"2345"); // ..=5 → 2..6
    assert_eq!(&v.rest[..], b"456789");
    assert_eq!(v.mid.as_ptr(), unsafe { frame.as_ptr().add(2) }, "slices share the frame");
    // короткий вход: out-of-bounds — ошибка, без клампа
    let err = FrameView::decode(Bytes::from_static(b"012")).unwrap_err();
    assert_eq!(err.kind, WireErrorKind::OutOfRange);
}

#[test]
fn context_decode_validates_with_external_verifier() {
    let ok = Signed { kind: 3, body: Bytes::from_static(b"x") };
    let bytes = ok.encode_to_bytes().unwrap(); // hook только на Decode: encode не проверяет
    let accepted = Signed::decode_with_context(bytes.clone(), &Verifier { allowed: 3 }).unwrap();
    assert_eq!(accepted, ok);
    let err = Signed::decode_with_context(bytes, &Verifier { allowed: 4 }).unwrap_err();
    assert_eq!(err.kind, WireErrorKind::Validation("signed.kind_not_allowed"));
}

#[test]
fn generic_models_encode_and_decode_for_concrete_types() {
    for b in batch_b() {
        roundtrip(&b);
    }
    for b in batch_e() {
        roundtrip(&b);
    }
}

#[test]
fn coverage_reports_are_recorded_with_independent_statuses() {
    use lib_codec::test_support::{record, reports, CoverageReport, Equality, ValuesSource};
    record(CoverageReport {
        model: "probe",
        target: "Probe",
        values: ValuesSource::DefaultOnly,
        equality: Equality::NoEquality,
        executed: true,
    });
    assert!(reports().iter().any(|r| r.model == "probe" && r.values == ValuesSource::DefaultOnly));
}
