use super::*;
use crate::runtime::tokio;
use bytes::Bytes;
use lib_protocol::{
    Message, envelope::EnvelopeKind, events::chat::ChatTarget, identifiers::IdUuid,
};

#[tokio::test]
async fn test_message_roundtrip() {
    use lib_protocol::commands::chat::ChatCommand;
    use lib_protocol::identifiers::ChannelId;
    use lib_protocol::{Envelope, ServiceType};

    // Создаем тестовое сообщение
    let channel_id = ChannelId::now_v7();

    let cmd = ChatCommand::Send {
        target: ChatTarget::Channel(channel_id),
        content: Bytes::from_static(b"Hello"),
        reply_to: None,
        nonce: 123,
    };

    let envelope = Envelope::new(
        ServiceType::Chat,
        EnvelopeKind::Command(lib_protocol::CommandType::Send),
        cmd,
    );

    // Сериализуем через encode (с длиной)
    let encoded = lib_protocol::encode(&envelope).unwrap();

    // Создаем Message из байтов
    let message = Message::<ChatCommand>::from_bytes(Bytes::from(encoded)).unwrap();

    // Проверяем
    assert_eq!(message.envelope.request_id, envelope.request_id);
    assert_eq!(message.envelope.service, envelope.service);
    assert_eq!(message.envelope.timestamp, envelope.timestamp);
    assert_eq!(message.envelope.kind, envelope.kind);
    assert_eq!(message.envelope.version, envelope.version);

    // Проверяем raw bytes
    let raw_bytes = message.into_bytes();
    assert!(raw_bytes.len() > 0);
}
