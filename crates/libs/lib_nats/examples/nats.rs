use bytes::Bytes;
use futures::StreamExt;
use lib_nats::message::{Core, NatsMessage, RecipientId, SenderId};
use lib_nats::{Error, NatsClient, Result};
use lib_protocol::identifiers::{ChannelId, IdUuid, UserId};
use lib_protocol::{Envelope, ServiceType, encode};
use lib_services::chat::{ChatCommand, ChatEvent, ChatTarget};
use lib_utils::time::Duration;
use tokio::task;
use tracing::{error, info};

#[cfg(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
))]
use tokio_with_wasm as tokio;

#[cfg(not(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
)))]
use tokio;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt::init();

    info!("🚀 Запускаем NATS тест...");

    let nats = async_nats::connect("nats://localhost:4222")
        .await
        .map_err(|e| Error::ConnectFailed(e.to_string()))?;

    let js = async_nats::jetstream::new(nats.clone());

    let mut nats_client = NatsClient::new(nats, js);

    // ===== 1. STREAM =====
    let stream_name = "chat-messages";
    let _stream = nats_client
        .get_or_create_stream(
            stream_name,
            vec![
                ServiceType::Chat.command_topic().to_string(),
                ServiceType::Chat.event_topic().to_string(),
            ],
            Duration::from_secs(30 * 24 * 60 * 60),
        )
        .await?;

    info!("📦 Stream '{}' готов", stream_name);

    // ===== 2. ИСТОРИЯ =====
    let nats_client_js = nats_client.clone();
    let _message_handler = task::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        info!("📜 Загружаем историю...");
        if let Err(e) = nats_client_js
            .fetch_history(
                stream_name,
                ServiceType::Chat.command_topic(),
                100,
                handle_history_message,
            )
            .await
        {
            error!("❌ Ошибка чтения истории: {}", e);
        }
    });

    // ===== 3. ПОДПИСКА НА СОБЫТИЯ =====
    let nats_client_events = nats_client.clone();
    let _event_handler = task::spawn(async move {
        let mut subscriber = match nats_client_events
            .subscribe_to_events(ServiceType::Chat)
            .await
        {
            Ok(sub) => sub,
            Err(e) => {
                error!("❌ Ошибка подписки: {}", e);
                return;
            }
        };

        info!("👀 Следим за событиями...");

        while let Some(msg) = subscriber.next().await {
            match NatsMessage::<Core>::from_bytes(msg.payload) {
                Ok(nats_msg) => {
                    info!(
                        "⚡ [target:{:?}, recipient:{:?}, type:{:?}] size={}",
                        nats_msg.target,
                        nats_msg.recipient,
                        nats_msg.msg_type,
                        nats_msg.payload.len()
                    );

                    // Декодируем внутренний Envelope (только заголовок)
                    match Envelope::<Bytes>::from_raw_bytes(&nats_msg.payload) {
                        Ok(envelope) => {
                            info!(
                                "   └─ Envelope: kind={:?}, request_id={}",
                                envelope.kind, envelope.request_id
                            );
                        }
                        Err(e) => {
                            info!("   └─ Failed to decode envelope: {}", e);
                        }
                    }
                }
                Err(e) => {
                    info!("⚡ error: {}", e);
                }
            }
        }
    });

    // ===== 4. ОТПРАВКА =====
    info!("\n📤 Отправляем тестовые данные...");

    let user_id = UserId::now_v7();
    let sender = SenderId::User(user_id);
    let channel_id = ChannelId::now_v7();
    let target = ChatTarget::Channel(channel_id);

    // Отправляем команды (сохранятся в JetStream)
    for i in 1..=3u64 {
        let cmd = ChatCommand::Send {
            target,
            content: Bytes::from(format!("Привет! Это сообщение #{}", i)),
            reply_to: None,
            nonce: 1000 + i,
        };

        // kind берётся из payload через IntoEnvelopeKind
        let envelope = Envelope::new(cmd);
        let envelope_bytes = encode(&envelope).unwrap();

        let nats_msg = NatsMessage::new_command(
            ServiceType::Chat,
            sender,
            RecipientId::UserId(user_id),
            Bytes::from(envelope_bytes),
        );

        nats_client.send_js(&nats_msg).await?;
        info!("💬 Команда #{} отправлена", i);
        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    // Отправляем событие "печатает"
    let typing_evt = ChatEvent::Typing { target, user_id };
    let typing_envelope = Envelope::new(typing_evt);
    let typing_bytes = encode(&typing_envelope).unwrap();
    let typing_nats = NatsMessage::new_event(
        ServiceType::Chat,
        sender,
        RecipientId::UserId(user_id),
        Bytes::from(typing_bytes),
    );
    nats_client.send(&typing_nats).await?;
    info!("✏️ Событие 'печатает' отправлено");

    // Отправляем событие "зашёл"
    let join_evt = ChatEvent::Joined { target, user_id };
    let join_envelope = Envelope::new(join_evt);
    let join_bytes = encode(&join_envelope).unwrap();
    let join_nats = NatsMessage::new_event(
        ServiceType::Chat,
        sender,
        RecipientId::UserId(user_id),
        Bytes::from(join_bytes),
    );
    nats_client.send(&join_nats).await?;
    info!("🚪 Событие 'зашел' отправлено");

    tokio::time::sleep(Duration::from_secs(2)).await;
    info!("✅ Тест завершен!");
    Ok(())
}

async fn handle_history_message(msg: async_nats::jetstream::Message) -> Result<()> {
    match NatsMessage::<Core>::from_bytes(msg.payload.clone()) {
        Ok(nats_msg) => {
            info!(
                "📜 [target:{:?}, recipient:{:?}, type:{:?}] size={}",
                nats_msg.target,
                nats_msg.recipient,
                nats_msg.msg_type,
                nats_msg.payload.len()
            );
        }
        Err(e) => {
            info!("📜 error: {}", e);
        }
    }
    msg.ack()
        .await
        .map_err(|e| Error::JetStreamAckFailed(e.to_string()))?;
    Ok(())
}
