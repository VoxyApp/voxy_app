//! Transport-neutral stream wire primitives.

use crate::identifiers::StreamId;
use serde::{Deserialize, Serialize};

/// Wire size of the stream kind discriminant.
pub const KIND_SIZE: usize = std::mem::size_of::<u16>();

/// A domain-neutral stream kind marker.
pub trait StreamKind {
    /// Discriminant encoded as a little-endian `u16` in the stream prefix.
    const KIND: Kind;
    /// Maximum message payload size in bytes.
    const SIZE: usize;
}

/// Wire-level stream kind discriminant.
#[derive(lib_codec::MessagePack)]
#[messagepack(transparent)]
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Kind(pub u16);

impl Kind {
    pub const fn new(raw: u16) -> Self {
        Self(raw)
    }
    pub const fn raw(self) -> u16 {
        self.0
    }
    #[inline(always)]
    pub const fn eq_const(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl From<u16> for Kind {
    fn from(raw: u16) -> Self {
        Self(raw)
    }
}
impl From<Kind> for u16 {
    fn from(kind: Kind) -> u16 {
        kind.0
    }
}
impl PartialEq<u16> for Kind {
    fn eq(&self, other: &u16) -> bool {
        self.0 == *other
    }
}
impl PartialEq<Kind> for u16 {
    fn eq(&self, other: &Kind) -> bool {
        *self == other.0
    }
}
impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A stream requested during the gateway handshake.
#[derive(lib_codec::MessagePack)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WantedStream {
    pub kind: Kind,
}
impl WantedStream {
    pub const fn new(kind: Kind) -> Self {
        Self { kind }
    }
}
impl From<Kind> for WantedStream {
    fn from(kind: Kind) -> Self {
        Self { kind }
    }
}

/// A stream opened by the server during the gateway handshake.
#[derive(lib_codec::MessagePack)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenedStream {
    pub kind: Kind,
    pub id: StreamId,
}
impl OpenedStream {
    pub const fn new(kind: Kind, id: StreamId) -> Self {
        Self { kind, id }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_keeps_numeric_wire_representation() {
        let kind = Kind::new(65535);
        assert_eq!(serde_json::to_string(&kind).unwrap(), "65535");
        assert_eq!(serde_json::from_str::<Kind>("65535").unwrap(), kind);
        assert_eq!(u16::from(kind), 65535);
        assert_eq!(KIND_SIZE, 2);
    }

    #[test]
    fn handshake_descriptors_keep_wire_fields() {
        let wanted = WantedStream::new(Kind::new(5));
        let opened = OpenedStream::new(wanted.kind, StreamId::new(42));
        assert_eq!(
            serde_json::to_value(wanted).unwrap(),
            serde_json::json!({"kind": 5})
        );
        let value = serde_json::to_value(opened).unwrap();
        assert_eq!(value["kind"], 5);
        assert_eq!(value.as_object().unwrap().len(), 2);
        assert_eq!(
            serde_json::from_value::<OpenedStream>(value).unwrap(),
            opened
        );
        assert!(serde_json::from_str::<WantedStream>(r#"{"kind":5,"extra":0}"#).is_err());
    }
}
