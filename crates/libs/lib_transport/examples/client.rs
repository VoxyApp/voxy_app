//! Example chat client: open a Chat bi-stream, send commands, receive events.
//!
//! Only the Chat kind for brevity. In production kinds live in
//! `lib_models::gateway::stream_kinds`, shared between server and client.

use bytes::Bytes;
use lib_crypto::random::Random;
use lib_models::chat::{ChatCommand, ChatEvent, ChatTarget};
use lib_protocol::{
    Envelope, Message,
    handler::{ClientRole, Role},
    identifiers::{ChannelId, IdUuid, StreamId, UserId},
};
#[cfg(not(target_arch = "wasm32"))]
use lib_transport::quic::QuicClient;
use lib_transport::{
    Result,
    quic::stream::{QuicStreamRecv, QuicStreamSend},
    stream::{Kind, Stream, StreamKind, StreamReader, StreamWriter},
    tls::TlsLoader,
};
use lib_utils::time::Duration;
use std::path::Path;
use tokio::sync::mpsc;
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
// Local stream kind (example only — real project: lib_models::gateway)
// ============================================================================

pub const KIND_CHAT: Kind = Kind(1);

pub struct ChatKind;
impl StreamKind for ChatKind {
    const KIND: Kind = KIND_CHAT;
    const SIZE: usize = 8192;
}

pub type ChatReader = StreamReader<ChatKind, QuicStreamRecv>;
pub type ChatWriter = StreamWriter<ChatKind, QuicStreamSend>;

// ============================================================================
// Main
// ============================================================================

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("debug")),
        )
        .init();

    TlsLoader::init_provider();
    TlsLoader::debug_cipher_info();

    // 1. Каналы
    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<ChatEvent>();
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<Envelope<ChatCommand>>();

    // 2. Подключение
    #[cfg(not(target_arch = "wasm32"))]
    let client = QuicClient::new(Path::new(".certs/cert.pem"))?;
    #[cfg(target_arch = "wasm32")]
    let client = QuicClient::new()?;

    let session = client
        .connect("https://127.0.0.1:4433".parse().unwrap())
        .await?;
    info!("✅ Connected to server");

    // 3. Открываем Chat bi-stream
    let stream_id = StreamId::rand();
    let (reader, writer) = Stream::open_bi(&session, stream_id, true).await?;
    info!("✅ Chat stream opened");

    let user_id = UserId::new_v4();
    let channel_id = ChannelId::new_v4();

    let event_user_id = user_id;
    let event_channel_id = channel_id;

    // 4. Обработчик стрима
    let handler_handle = tokio::spawn(async move {
        let handler = ChatStreamHandler::<ClientRole>::new(reader, writer, event_tx, cmd_rx);
        handler.run().await;
    });

    // 5. Обработчик событий
    let event_handler = tokio::spawn(async move {
        while let Some(event) = event_rx.recv().await {
            match event {
                ChatEvent::MessageCreated { message } => {
                    if message.user_id == event_user_id
                        && message.target == ChatTarget::Channel(event_channel_id)
                    {
                        info!(
                            "✅ My message confirmed! ID: {}, Content: '{:?}'",
                            message.id, message.content
                        );
                    } else {
                        info!(
                            "📨 New message from {}: '{:?}'",
                            message.user_id, message.content
                        );
                    }
                }
                ChatEvent::Typing { target, user_id } => {
                    info!("✏️ User {} typing in target {:?}", user_id, target);
                }
                ChatEvent::Joined { target, user_id } => {
                    info!("👋 User {} joined target {:?}", user_id, target);
                }
                ChatEvent::Left { target, user_id } => {
                    info!("👋 User {} left target {:?}", user_id, target);
                }
                ChatEvent::Delivered { message_id, nonce } => {
                    info!("✅ Message {} with nonce {} delivered", message_id, nonce);
                }
                ChatEvent::Read {
                    target,
                    user_id,
                    up_to,
                } => {
                    info!(
                        "👀 User {} read messages up to {} in target {:?}",
                        user_id, up_to, target
                    );
                }
                _ => info!("📨 Other event: {:?}", event),
            }
        }
    });

    // 6. Отправка команд
    for i in 0..5 {
        let cmd = ChatCommand::Send {
            target: ChatTarget::Channel(channel_id),
            content: Bytes::copy_from_slice(format!("Hello from client! Message {}", i).as_bytes()),
            nonce: 1000 + i,
            reply_to: None,
        };
        let envelope = Envelope::new(cmd);

        info!("📤 Sending message {}... (nonce: {})", i, 1000 + i);
        cmd_tx.send(envelope).unwrap();

        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    tokio::time::sleep(Duration::from_secs(1)).await;

    handler_handle.abort();
    event_handler.abort();

    info!("✅ Test completed");
    Ok(())
}

// ============================================================================
// Chat handler
// ============================================================================

pub struct ChatStreamHandler<R: Role> {
    reader: ChatReader,
    writer: ChatWriter,
    event_tx: Option<mpsc::UnboundedSender<ChatEvent>>,
    cmd_rx: Option<mpsc::UnboundedReceiver<Envelope<ChatCommand>>>,
    _role: std::marker::PhantomData<R>,
}

impl ChatStreamHandler<ClientRole> {
    pub fn new(
        reader: ChatReader,
        writer: ChatWriter,
        event_tx: mpsc::UnboundedSender<ChatEvent>,
        cmd_rx: mpsc::UnboundedReceiver<Envelope<ChatCommand>>,
    ) -> Self {
        Self {
            reader,
            writer,
            event_tx: Some(event_tx),
            cmd_rx: Some(cmd_rx),
            _role: std::marker::PhantomData,
        }
    }

    pub async fn run(mut self) {
        info!("✅ Chat stream handler started");

        let (internal_tx, mut internal_rx) = mpsc::unbounded_channel::<Message<ChatEvent>>();

        let mut reader = self.reader;
        let mut writer = self.writer;
        let event_tx = self.event_tx.take().unwrap();
        let mut cmd_rx = self.cmd_rx.take().unwrap();

        // === 1. READER TASK ===
        let reader_task = tokio::spawn(async move {
            loop {
                match reader.receive_message::<ChatEvent>().await {
                    Ok(Some(message)) => {
                        if internal_tx.send(message).is_err() {
                            warn!("Internal channel closed, stopping reader");
                            break;
                        }
                    }
                    Ok(None) => {
                        info!("Server closed the stream");
                        break;
                    }
                    Err(e) => {
                        warn!("Error reading event: {}", e);
                        break;
                    }
                }
            }
        });

        // === 2. WRITER TASK ===
        let writer_task = tokio::spawn(async move {
            while let Some(envelope) = cmd_rx.recv().await {
                if let Err(e) = writer.send_message(&envelope).await {
                    warn!("Error sending command: {}", e);
                }
            }
        });

        // === 3. PROCESSOR TASK ===
        let processor_task = tokio::spawn(async move {
            while let Some(message) = internal_rx.recv().await {
                _ = event_tx.send(message.envelope.payload);
            }
        });

        let _ = tokio::join!(reader_task, writer_task, processor_task);
        info!("Chat stream handler stopped");
    }
}
