//! Example chat server: accept any bi-directional stream, dispatch by kind.
//!
//! Only two stream kinds (Control, Chat) for brevity. In production kinds live
//! in `lib_models::gateway::stream_kinds`, shared between server and client.

use lib_models::chat::{ChatCommand, ChatEvent, ChatMessage};
use lib_protocol::Message;
use lib_protocol::handler::{Handler, Role, ServerRole};
use lib_protocol::identifiers::{IdUuid, StreamId, UserId};
use lib_protocol::{Envelope, identifiers::MessageId};
use lib_quic::stream::{
    Kind, QuicStream, QuicStreamKind, QuicStreamReader, QuicStreamWriter, reset_code,
};
use lib_quic::tls::TlsLoader;
use lib_quic::{Error, Result};
use std::path::Path;
use tracing::{info, warn};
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

// ============================================================================
// Local stream kinds (example only — real project: lib_models::gateway)
// ============================================================================

pub const KIND_CONTROL: Kind = Kind(0);
pub const KIND_CHAT: Kind = Kind(1);

pub struct ControlKind;
pub struct ChatKind;

impl QuicStreamKind for ControlKind {
    const KIND: Kind = KIND_CONTROL;
    const SIZE: usize = 4096;
}
impl QuicStreamKind for ChatKind {
    const KIND: Kind = KIND_CHAT;
    const SIZE: usize = 8192;
}

pub type ControlReader = QuicStreamReader<ControlKind>;
pub type ControlWriter = QuicStreamWriter<ControlKind>;
pub type ChatReader = QuicStreamReader<ChatKind>;
pub type ChatWriter = QuicStreamWriter<ChatKind>;

// ============================================================================
// Connection handler
// ============================================================================

async fn handle_connection(session: Session, _state: DummyState) -> Result<()> {
    info!("New client connected: {}", session.remote_address());

    while let Ok((prefix, mut send, recv)) = QuicStream::accept_bi_raw(&session).await {
        tracing::debug!("Processing stream {:?} kind={}", prefix.id, prefix.kind);

        match prefix.kind {
            KIND_CONTROL => {
                info!("Control stream {:?}", prefix.id);
                let (_reader, _writer) =
                    QuicStream::from_bi_parts::<ControlKind>(send, recv, prefix.id, true);
                // TODO: spawn ControlHandler
            }
            KIND_CHAT => {
                info!("Chat stream {:?}", prefix.id);
                let (reader, writer) =
                    QuicStream::from_bi_parts::<ChatKind>(send, recv, prefix.id, true);
                tokio::spawn(async move {
                    ChatStreamHandler::<ServerRole>::new(reader, writer)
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

// ============================================================================
// Chat handler
// ============================================================================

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

                let new_message = ChatMessage {
                    id: message_id,
                    target,
                    user_id: UserId::from_u128(3),
                    content: content.clone(),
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
