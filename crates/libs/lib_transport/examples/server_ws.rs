//! Example control server over the WS backend.

use lib_models::chat::{ChatCommand, ChatEvent, ChatMessage};
use lib_protocol::Message;
use lib_protocol::handler::{Handler, Role, ServerRole};
use lib_protocol::identifiers::{MessageId, StreamId, UserId};
use lib_protocol::{Envelope, identifiers::IdUuid};
use lib_transport::stream::{Kind, StreamKind, StreamReader, StreamWriter};
use lib_transport::ws::{WsServer, WsTransport};
use lib_transport::{Error, Result, StreamTransport};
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
// Local stream kinds
// ============================================================================

pub const KIND_CONTROL: Kind = Kind(0);

pub struct ControlKind;

impl StreamKind for ControlKind {
    const KIND: Kind = KIND_CONTROL;
    const SIZE: usize = 4096;
}

pub type ControlReader<T> = StreamReader<ControlKind, <T as StreamTransport>::Recv>;
pub type ControlWriter<T> = StreamWriter<ControlKind, <T as StreamTransport>::Send>;

// ============================================================================
// Connection handler
// ============================================================================

async fn handle_connection(transport: WsTransport, _state: DummyState) -> Result<()> {
    info!("New client connected");

    let (_prefix, reader, writer) = transport.accept_bi::<ControlKind>(true).await?;

    ControlStreamHandler::<WsTransport, ServerRole>::new(reader, writer)
        .run_loop()
        .await;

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
    use lib_transport::ws::WsServer;

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::new("debug"), // EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("debug")),
        )
        .init();

    let server = WsServer::new(
        "127.0.0.1:4433".parse()?,
        Path::new(".certs/cert.pem"),
        Path::new(".certs/key.pem"),
    )?;

    info!("🚀 Control server starting on 127.0.0.1:4433");
    server.run(handle_connection, DummyState).await?;

    Ok(())
}

// ============================================================================
// Control handler
// ============================================================================

pub struct ControlStreamHandler<T, R>
where
    T: StreamTransport + 'static,
    R: Role + 'static,
{
    reader: ControlReader<T>,
    writer: ControlWriter<T>,
    // fn() -> R — Send + Sync независимо от R, поэтому `R: Role` не обязан
    // быть Send. Без этого PhantomData<R> тянет Send от роли в tokio::spawn.
    _role: std::marker::PhantomData<fn() -> R>,
}

impl<T: StreamTransport + 'static, R: Role + 'static> ControlStreamHandler<T, R> {
    pub fn new(reader: ControlReader<T>, writer: ControlWriter<T>) -> Self {
        Self {
            reader,
            writer,
            _role: std::marker::PhantomData,
        }
    }
}

impl<T: StreamTransport + 'static, R: Role + 'static> Handler for ControlStreamHandler<T, R> {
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
                    info!("📨 Sent response");
                }
            }
            other => {
                info!("Unhandled command: {:?}", other);
            }
        }

        Ok(false)
    }

    async fn receive(&mut self) -> Result<Option<Self::Message>> {
        self.reader.receive_message().await
    }
}
