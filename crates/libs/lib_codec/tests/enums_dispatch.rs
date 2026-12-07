use bytes::Bytes;
use lib_codec::{Dispatch, MessagePack, Reader, WireDecode, WireEncode, WireError, WireErrorKind, WireResult, Writer};
use serde::{Deserialize, Serialize};

// ---------- enum_repr = NameMap против rmp-serde ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, MessagePack)]
#[messagepack(enum_repr = NameMap)]
pub enum Target {
    Channel(u64),
    Chat(u32),
    Guild(u8),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, MessagePack)]
#[messagepack(enum_repr = NameMap, test_cases = kind_cases)]
pub enum Kind {
    Direct,
    Group,
    Guild(u64),
    Named(String),
}

fn kind_cases() -> Vec<Kind> {
    vec![Kind::Direct, Kind::Group, Kind::Guild(77), Kind::Named("x".into())]
}

#[test]
fn name_map_bytes_identical_to_rmp_serde() {
    for t in [Target::Channel(0), Target::Channel(u64::MAX), Target::Chat(300), Target::Guild(255)] {
        let old = rmp_serde::to_vec(&t).unwrap();
        assert_eq!(&old[..], &t.encode_to_bytes().unwrap()[..], "{t:?}");
        assert_eq!(Target::decode(old.into()).unwrap(), t);
    }
    for k in kind_cases() {
        let old = rmp_serde::to_vec(&k).unwrap();
        assert_eq!(&old[..], &k.encode_to_bytes().unwrap()[..], "{k:?}");
        assert_eq!(rmp_serde::from_slice::<Kind>(&old).unwrap(), k);
    }
}

#[test]
fn name_map_rejects_unknown_variant_wrong_shape_and_arity() {
    // строка с неизвестным именем
    let e = Kind::decode(Bytes::from_static(&[0xa3, b'X', b'Y', b'Z'])).unwrap_err();
    assert_eq!(e.kind, WireErrorKind::UnknownVariant);
    // data-вариант строкой без значения
    assert!(Kind::decode(Bytes::from_static(&[0xa5, b'G', b'u', b'i', b'l', b'd'])).is_err());
    // map из двух элементов
    assert!(Kind::decode(Bytes::from_static(&[0x82, 0xa1, b'a', 1, 0xa1, b'b', 2])).is_err());
}

// ---------- dispatch по внешнему ключу ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, MessagePack)]
#[messagepack(enum_repr = NameMap)]
pub enum Svc {
    Chat,
    Voice,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    Ping { n: u64 },
    Say { text: String, loud: bool },
}

impl Dispatch<(u8, u16)> for Body {
    fn key(&self) -> (u8, u16) {
        match self {
            Body::Ping { .. } => (1, 10),
            Body::Say { .. } => (1, 11),
        }
    }
    fn encode_body(&self, w: &mut Writer) -> WireResult<()> {
        match self {
            Body::Ping { n } => {
                w.write_array_len(1);
                n.encode_wire(w)
            }
            Body::Say { text, loud } => {
                w.write_array_len(2);
                text.encode_wire(w)?;
                loud.encode_wire(w)
            }
        }
    }
    fn decode_body(key: (u8, u16), r: &mut Reader<'_>) -> WireResult<Self> {
        let at = r.position();
        let n = r.read_array_len()? as usize;
        match key {
            (1, 10) if n == 1 => Ok(Body::Ping { n: u64::decode_wire(r)? }),
            (1, 11) if n == 2 => Ok(Body::Say { text: String::decode_wire(r)?, loud: bool::decode_wire(r)? }),
            (1, 10 | 11) => Err(WireError::new(WireErrorKind::LengthMismatch { expected: 0, found: n }, at)),
            _ => Err(WireError::new(WireErrorKind::UnknownDiscriminant(u64::from(key.1)), at)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, MessagePack)]
pub struct Env<T> {
    pub id: u64,
    pub service: u8,
    pub kind: u16,
    #[messagepack(payload(service = service, kind = kind))]
    pub payload: T,
}

/// Проекция по ключу не нужна: проверяем и маршрутизацию без payload.
#[derive(Debug, Clone, Copy, PartialEq, MessagePack)]
#[messagepack(of = Env)]
pub struct Route {
    pub id: u64,
    pub kind: u16,
}

#[test]
fn payload_dispatch_roundtrips_by_header_key() {
    for body in [Body::Ping { n: 9 }, Body::Say { text: "hi".into(), loud: true }] {
        let (service, kind) = body.key();
        let env = Env { id: 5, service, kind, payload: body };
        let bytes = env.encode_to_bytes().unwrap();
        assert_eq!(Env::<Body>::decode(bytes.clone()).unwrap(), env);
        // маршрут читается без знания типа payload
        assert_eq!(Route::decode(bytes).unwrap(), Route { id: 5, kind });
    }
}

#[test]
fn encode_rejects_header_that_contradicts_payload() {
    let env = Env { id: 1, service: 1, kind: 11, payload: Body::Ping { n: 1 } };
    let err = env.encode_to_bytes().unwrap_err();
    assert!(matches!(err.kind, WireErrorKind::Custom(_)));
    assert_eq!(err.field, "payload");
}

#[test]
fn decode_uses_header_key_and_rejects_unknown_kind() {
    // kind = 99 не известен диспетчеру
    let mut raw = vec![0x94, 5, 1, 99, 0x91, 1];
    assert!(Env::<Body>::decode(raw.clone().into()).is_err());
    // тот же кадр с kind=10: валиден
    raw[3] = 10;
    assert_eq!(Env::<Body>::decode(raw.into()).unwrap().payload, Body::Ping { n: 1 });
}
