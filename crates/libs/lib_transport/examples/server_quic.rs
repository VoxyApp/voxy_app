//! Example chat server: accept any bi-directional stream, dispatch by kind.
//!
//! Only two stream kinds (Control, Chat) for brevity. In production kinds live
//! in `lib_models::gateway::stream_kinds`, shared between server and client.

use lib_models::chat::{ChatCommand, ChatEvent, ChatMessage};
use lib_protocol::Message;
use lib_protocol::handler::{Handler, Role, ServerRole};
use lib_protocol::identifiers::{MessageId, StreamId, UserId};
use lib_protocol::{Envelope, identifiers::IdUuid};
use lib_transport::quic::transport::QuicTransport;
use lib_transport::stream::{Kind, StreamKind, StreamReader, StreamWriter, reset_code};
use lib_transport::tls::TlsLoader;
use lib_transport::{Error, Result, StreamSend, StreamTransport};
use std::path::Path;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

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

// ============================================================================
// Local stream kinds (example only — real project: lib_models::gateway)
// ============================================================================

pub const KIND_CONTROL: Kind = Kind(0);
pub const KIND_CHAT: Kind = Kind(1);

pub struct ControlKind;
pub struct ChatKind;

impl StreamKind for ControlKind {
    const KIND: Kind = KIND_CONTROL;
    const SIZE: usize = 4096;
}
impl StreamKind for ChatKind {
    const KIND: Kind = KIND_CHAT;
    const SIZE: usize = 8192;
}

/// Типизированные reader/writer над любым транспортом.
pub type ControlReader<T> = StreamReader<ControlKind, <T as StreamTransport>::Recv>;
pub type ControlWriter<T> = StreamWriter<ControlKind, <T as StreamTransport>::Send>;
pub type ChatReader<T> = StreamReader<ChatKind, <T as StreamTransport>::Recv>;
pub type ChatWriter<T> = StreamWriter<ChatKind, <T as StreamTransport>::Send>;

// ============================================================================
// Connection handler
// ============================================================================

/// Диспетчер входящих стримов. Пример — QUIC-сервер, поэтому транспорт
/// конкретный; функцию можно сделать дженериком по `StreamTransport`,
/// если понадобится общий диспетчер для QUIC и WS.
async fn handle_connection(transport: QuicTransport, _state: DummyState) -> Result<()> {
    info!(
        "New client connected: {:?}",
        transport.session().remote_address()
    );

    while let Ok((prefix, mut send, recv)) = transport.accept_bi_raw().await {
        tracing::debug!("Processing stream {:?} kind={}", prefix.id, prefix.kind);

        match prefix.kind {
            KIND_CONTROL => {
                info!("Control stream {:?}", prefix.id);
                let (_reader, _writer) = (
                    StreamReader::<ControlKind, _>::new(prefix.id, recv),
                    StreamWriter::<ControlKind, _>::new(prefix.id, send, true),
                );
                // TODO: spawn ControlHandler
            }
            KIND_CHAT => {
                info!("Chat stream {:?}", prefix.id);
                let reader = StreamReader::<ChatKind, _>::new(prefix.id, recv);
                let writer = StreamWriter::<ChatKind, _>::new(prefix.id, send, true);
                tokio::spawn(async move {
                    ChatStreamHandler::<QuicTransport, ServerRole>::new(reader, writer)
                        .run_loop()
                        .await;
                });
            }
            other => {
                warn!(
                    "Unknown stream kind {} for {:?}, rejecting",
                    other, prefix.id
                );
                let _ = send.reset(reset_code::REQUEST_CANCELLED);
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
    use lib_transport::quic::QuicServer;

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("debug")),
        )
        .init();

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

// ============================================================================
// Chat handler — generic по транспорту: один и тот же код работает и на QUIC,
// и на WS (и на mock в тестах).
// ============================================================================

pub struct ChatStreamHandler<T, R>
where
    T: StreamTransport + 'static,
    R: Role + 'static,
{
    reader: ChatReader<T>,
    writer: ChatWriter<T>,
    // fn() -> R — Send + Sync независимо от R, поэтому `R: Role` не обязан
    // быть Send. Без этого PhantomData<R> тянет Send от роли в tokio::spawn.
    _role: std::marker::PhantomData<fn() -> R>,
}

impl<T: StreamTransport + 'static, R: Role + 'static> ChatStreamHandler<T, R> {
    pub fn new(reader: ChatReader<T>, writer: ChatWriter<T>) -> Self {
        Self {
            reader,
            writer,
            _role: std::marker::PhantomData,
        }
    }
}

impl<T: StreamTransport + 'static, R: Role + 'static> Handler for ChatStreamHandler<T, R> {
    type Message = Message<ChatCommand>;
    type Error = Error;

    async fn handle(&mut self, message: Self::Message) -> Result<bool> {
        match message.envelope.payload {
            ChatCommand::Send {
                target, content, ..
            } => {
                let message_id = MessageId::now_v7();
                info!("💾 Created message {} in target {:?}", message_id, target);

                let new_message = ChatMessage {
                    id: message_id,
                    target,
                    user_id: UserId::from_u128(3),
                    content: match lib_protocol::types::Utf8Bytes::try_from(content) {
                                            Ok(content) => content,
                                            Err(error) => {
                                                warn!("Invalid UTF-8 chat content: {error}");
                                                return Ok(false);
                                            }
                                        },
                    created_at: chrono::Utc::now().timestamp_micros(),
                    edited_at: None,
                    reply_to: None,
                };

                let created_event = ChatEvent::MessageCreated {
                    message: new_message,
                };
                let response_envelope =
                    Envelope::with_id(message.envelope.request_id, created_event);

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
