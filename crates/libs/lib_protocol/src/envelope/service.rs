//! Трейт «сервис объявляет свои Command/Event».

use crate::envelope::payload::EnvelopePayload;
use crate::types::ServiceType;

/// Маркер-тип сервиса. Связывает `ServiceType` с парой `(Command, Event)`.
///
/// Используется там, где нужна generic-функция над сервисом:
/// `fn log<S: Service>(env: &Envelope<S::Command>)`.
pub trait Service: Send + Sync + 'static {
    const SERVICE: ServiceType;
    type Command: EnvelopePayload;
    type Event: EnvelopePayload;
}
