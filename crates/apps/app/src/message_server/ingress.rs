//! Decode existing chat event bodies without replacing the transport protocol.
use lib_models::{ServiceType, chat::ChatEvent};
use lib_protocol::{
    bytes::Bytes,
    codec::{CodecError, rmp_serde},
    envelope::{Envelope, EnvelopePayload},
};

/// The original body remains available for persistence or forwarding. Serde owns
/// decoded fields; retaining this buffer does not make deserialization zero-copy.
#[derive(Debug)]
pub struct ChatIngress {
    raw: Envelope<Bytes>,
    event: ChatEvent,
}

impl ChatIngress {
    pub fn decode(raw: Envelope<Bytes>) -> Result<Self, CodecError> {
        if raw.version != lib_protocol::PROTOCOL_VERSION {
            return Err(CodecError::Protocol("unsupported chat protocol version".into()));
        }
        if raw.service != ServiceType::Chat.kind() {
            return Err(CodecError::Protocol("expected chat service".into()));
        }
        let mut decoder = rmp_serde::Deserializer::new(std::io::Cursor::new(raw.payload.as_ref()));
        let event = ChatEvent::deserialize_body(raw.kind, &mut decoder)?;
        if decoder.position() != raw.payload.len() as u64 {
            return Err(CodecError::Protocol("trailing chat event bytes".into()));
        }
        Ok(Self { raw, event })
    }

    pub fn event(&self) -> &ChatEvent {
        &self.event
    }

    pub fn raw(&self) -> &Envelope<Bytes> {
        &self.raw
    }

    pub fn into_parts(self) -> (Envelope<Bytes>, ChatEvent) {
        (self.raw, self.event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_models::chat::{ChatEventType, ChatMessage, ChatTarget};
    use lib_protocol::{codec, identifiers::{ChatId, IdUuid, MessageId, UserId}};
    use lib_protocol::types::Utf8Bytes;

    fn message() -> ChatMessage {
        ChatMessage {
            id: MessageId::from_u128(1),
            target: ChatTarget::Chat(ChatId::from_u128(2)),
            user_id: UserId::from_u128(3),
            content: Utf8Bytes::from_static("Привет 👋"),
            created_at: 123,
            edited_at: None,
            reply_to: None,
        }
    }

    fn raw(event: ChatEvent) -> Envelope<Bytes> {
        let body = codec::to_bytes(&event).unwrap();
        let envelope = Envelope::new(event);
        Envelope {
            request_id: envelope.request_id,
            timestamp: envelope.timestamp,
            version: envelope.version,
            service: envelope.service,
            kind: envelope.kind,
            payload: body,
        }
    }

    #[test]
    fn history_uses_shared_messages_and_preserves_original_buffer() {
        let original = message();
        let envelope = raw(ChatEvent::History {
            target: original.target,
            messages: vec![original.clone()],
        });
        let pointer = envelope.payload.as_ptr();
        let request_id = envelope.request_id;
        let decoded = ChatIngress::decode(envelope).unwrap();
        assert_eq!(decoded.raw().payload.as_ptr(), pointer);
        assert_eq!(decoded.raw().request_id, request_id);
        let ChatEvent::History { messages, .. } = decoded.event() else { panic!("expected history") };
        assert_eq!(messages, &[original]);
    }

    #[test]
    fn rejects_invalid_utf8_in_edit_body() {
        let target = message().target;
        let mut envelope = raw(ChatEvent::Edited {
            target,
            message_id: message().id,
            content: Utf8Bytes::from_static("valid"),
        });
        envelope.payload = codec::to_bytes(&(target, message().id, Bytes::from_static(&[0xff]))).unwrap();
        assert!(ChatIngress::decode(envelope).is_err());
    }

    #[test]
    fn rejects_wrong_service_version_kind_and_trailing_data() {
        let mut envelope = raw(ChatEvent::MessageCreated { message: message() });
        envelope.service = ServiceType::Gateway.kind();
        assert!(ChatIngress::decode(envelope).is_err());
        let mut envelope = raw(ChatEvent::MessageCreated { message: message() });
        envelope.version = lib_protocol::PROTOCOL_VERSION.wrapping_add(1);
        assert!(ChatIngress::decode(envelope).is_err());
        let mut envelope = raw(ChatEvent::MessageCreated { message: message() });
        envelope.kind = lib_models::chat::ChatCommandType::Send.into_kind();
        assert!(ChatIngress::decode(envelope).is_err());
        let mut envelope = raw(ChatEvent::MessageCreated { message: message() });
        let mut body = envelope.payload.to_vec();
        body.push(0xc0);
        envelope.payload = Bytes::from(body);
        assert!(ChatIngress::decode(envelope).is_err());
        let mut envelope = raw(ChatEvent::MessageCreated { message: message() });
        envelope.kind = lib_protocol::envelope::EnvelopeKind::from_event(255);
        assert!(ChatIngress::decode(envelope).is_err());
    }
}
