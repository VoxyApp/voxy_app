use lib_crypto::random::Random;
use lib_protocol::Message;
use lib_protocol::handler::{Handler, Role, ServerRole};
use lib_protocol::identifiers::{IdUuid, StreamId, UserId};
use lib_protocol::{
    Envelope, StreamType,
    commands::chat::ChatCommand,
    events::chat::{ChatEvent, ChatMessage},
    identifiers::MessageId,
};
use lib_quic::stream::{ChatReader, ChatWriter, QuicStream};
use lib_quic::tls::TlsLoader;
use lib_quic::{Error, Result};
use std::path::Path;
use tracing::{error, info, warn};
use webtrans::Session;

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

async fn handle_connection(session: Session, _state: DummyState) -> Result<()> {
    info!("New client connected: {}", session.remote_address());

    // Принимаем стримы от клиента с определением типа
    while let Ok((stream_type, send, recv)) = QuicStream::accept_bi_with_type(&session).await {
        let stream_id = StreamId::rand();
        tracing::debug!(
            "Processing stream {:?} of type {:?}",
            stream_id,
            stream_type
        );

        // В зависимости от типа создаем нужный обработчик
        match stream_type {
            StreamType::Control => {
                info!("Starting control stream handler for {:?}", stream_id);
                let (_reader, _writer) = QuicStream::control_from_parts(send, recv, true)?;
                // Здесь запускаем ваш ControlStreamHandler
                // let handler = ControlStreamHandler::new(reader, writer);
                // tokio::spawn(handler.run());
            }

            StreamType::Chat => {
                info!("Starting chat stream handler for {:?}", stream_id);
                match QuicStream::chat_from_parts(send, recv, true) {
                    Ok((reader, writer)) => {
                        tokio::spawn(async move {
                            let handler = ChatStreamHandler::<ServerRole>::new(reader, writer);
                            handler.run_loop().await;
                        });
                    }
                    Err(e) => {
                        error!("Failed to create chat stream: {}", e);
                    }
                }
            }

            StreamType::File => {
                info!("Starting file stream handler for {:?}", stream_id);
                let (_reader, _writer) = QuicStream::file_from_parts(send, recv, true)?;
                // Здесь запускаем FileStreamHandler
            }

            StreamType::Notification => {
                info!("Starting notification stream handler for {:?}", stream_id);
                let (_reader, _writer) = QuicStream::notification_from_parts(send, recv, true)?;
                // Здесь запускаем NotificationStreamHandler
            }

            StreamType::Presence => {
                info!("Starting presence stream handler for {:?}", stream_id);
                let (_reader, _writer) = QuicStream::presence_from_parts(send, recv, true)?;
                // Здесь запускаем PresenceStreamHandler
            }

            StreamType::VoiceControl => {
                info!("Starting voice control stream handler for {:?}", stream_id);
                let (_reader, _writer) = QuicStream::voice_control_from_parts(send, recv, true)?;
                // Здесь запускаем VoiceControlStreamHandler
            }
        }
    }

    Ok(())
}

#[derive(Clone)]
pub struct DummyState;

#[tokio::main]
#[cfg(not(feature = "server"))]
async fn main() -> Result<()> {
    panic!("this example requires `server` feature to be enabled")
}

#[tokio::main]
#[cfg(feature = "server")]
async fn main() -> Result<()> {
    use lib_quic::server::QuicServer;

    tracing_subscriber::fmt::init();

    TlsLoader::init_provider();
    TlsLoader::debug_cipher_info();

    let server = QuicServer::new(
        "127.0.0.1:4433".parse()?,
        Path::new(".certs/cert.pem"),
        Path::new(".certs/key.pem"),
    )?;

    info!("🚀 Chat server starting on 127.0.0.1:4433");
    server.run(handle_connection, DummyState).await?;

    Ok(())
}

pub struct ChatStreamHandler<R: Role> {
    reader: ChatReader,
    writer: ChatWriter,
    _role: std::marker::PhantomData<R>,
}

impl ChatStreamHandler<ServerRole> {
    pub fn new(reader: ChatReader, writer: ChatWriter) -> Self {
        Self {
            reader,
            writer,
            _role: std::marker::PhantomData,
        }
    }
}

impl Handler for ChatStreamHandler<ServerRole> {
    type Message = Message<ChatCommand>;
    type Error = Error;

    async fn handle(&mut self, message: Self::Message) -> Result<bool> {
        match message.envelope.payload {
            ChatCommand::Send {
                target, content, ..
            } => {
                let message_id = MessageId::now_v7();
                info!("💾 Created message {} in target {:?}", message_id, target);

                // 1. Создаем сообщение
                let new_message = ChatMessage {
                    id: message_id,
                    target,
                    // В реальности берем из токена авторизации
                    user_id: UserId::from_u128(3),
                    content: content.clone(),
                    created_at: chrono::Utc::now().timestamp_micros(),
                    edited_at: None,
                    reply_to: None,
                };

                // 2. Отправляем событие MessageCreated обратно клиенту
                let created_event = ChatEvent::MessageCreated(new_message.clone());
                let response_envelope = Envelope::with_id(
                    message.envelope.request_id,
                    message.envelope.service,
                    message.envelope.kind,
                    created_event,
                );

                if let Err(e) = self.writer.send_message(&response_envelope).await {
                    warn!("Failed to send response: {}", e);
                } else {
                    info!("📨 Sent MessageCreated confirmation");
                }
            }
            _ => {
                info!("Unhandled command: {:?}", message.envelope.payload);
            }
        }

        Ok(false)
    }

    async fn receive(&mut self) -> Result<Option<Self::Message>> {
        self.reader.receive_message().await
    }
}
