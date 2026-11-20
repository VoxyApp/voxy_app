//! Service identity and `Service` marker trait.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::envelope::payload::EnvelopePayload;

/// Wire-service discriminant. Raw `u16` — same pattern as `Kind(u16)` in
/// `lib_transport`. `lib_protocol` does not know which services exist; the
/// named `ServiceType` enum lives in `lib_models::service`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ServiceKind(pub u16);

impl ServiceKind {
    #[inline]
    pub const fn new(id: u16) -> Self {
        Self(id)
    }

    #[inline]
    pub const fn raw(self) -> u16 {
        self.0
    }
}

impl std::fmt::Display for ServiceKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl Serialize for ServiceKind {
    #[inline]
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u16(self.0)
    }
}

impl<'de> Deserialize<'de> for ServiceKind {
    #[inline]
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        u16::deserialize(d).map(Self)
    }
}

/// Type-level identity сервиса. Одна unit-структура на сервис.
pub trait ServiceTypeTrait: Send + Sync + 'static {
    const SERVICE: ServiceKind;
}

/// Marker trait tying a service to its `(Command, Event)` payload pair.
pub trait ServiceTrait: ServiceTypeTrait {
    type Command: EnvelopePayload;
    type Event: EnvelopePayload;
}
