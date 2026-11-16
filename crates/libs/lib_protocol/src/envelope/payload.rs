//! Трейт для payload'ов команд и событий.

use serde::{Deserializer, Serialize};
use std::marker::PhantomData;

use crate::envelope::kind::EnvelopeKind;
use crate::envelope::{ServiceKind, ServiceTypeTrait};

/// Payload знает свой сервис и свой wire-kind.
///
/// `Serialize` реализуется на самом payload'е — сериализует **только тело**
/// (tuple полей / одно значение), без тега варианта: вариант уже закодирован
/// в `Envelope.kind` (u16) в заголовке.
///
/// `deserialize_body` вызывается из `Envelope::deserialize` через
/// `DeserializeSeed` — обычный `Deserialize` не имеет доступа к `kind` из
/// заголовка, поэтому десериализация payload'а всегда идёт через этот метод.
pub trait EnvelopePayload: Serialize + Send + Sync + 'static {
    /// Сервис, к которому относится payload.
    type Service: ServiceTypeTrait;

    const SERVICE: ServiceKind = Self::Service::SERVICE;

    /// Wire-kind этого payload'а.
    fn envelope_kind(&self) -> EnvelopeKind;

    /// Десериализовать тело, зная kind из header'а.
    fn deserialize_body<'de, D>(kind: EnvelopeKind, d: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
        Self: Sized;
}

/// `DeserializeSeed`, передающий `kind` из заголовка в десериализацию тела.
pub(crate) struct PayloadSeed<T> {
    pub kind: EnvelopeKind,
    pub _marker: PhantomData<T>,
}

impl<'de, T: EnvelopePayload> serde::de::DeserializeSeed<'de> for PayloadSeed<T> {
    type Value = T;

    #[inline]
    fn deserialize<D>(self, d: D) -> Result<T, D::Error>
    where
        D: Deserializer<'de>,
    {
        T::deserialize_body(self.kind, d)
    }
}
