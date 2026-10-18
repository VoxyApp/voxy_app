use bytes::Bytes;
use lib_protocol::{
    Envelope, Message,
    commands::chat::ChatCommand,
    events::chat::{ChatEvent, ChatTarget},
    handler::{ClientRole, Role},
    identifiers::{ChannelId, IdUuid, UserId},
};
use lib_quic::{
    Result,
    client::QuicClient,
    stream::{ChatReader, ChatWriter, QuicStream},
    tls::TlsLoader,
};
use lib_utils::time::Duration;
use std::path::Path;
use tokio::sync::mpsc;
use tracing::{info, warn};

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

    TlsLoader::init_provider();
    TlsLoader::debug_cipher_info();

    // 1. Создаем каналы
    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<ChatEvent>();
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<Envelope<ChatCommand>>();

    // 2. Подключаемся к серверу
    #[cfg(not(target_arch = "wasm32"))]
    let client = QuicClient::new(Path::new(".certs/cert.pem"))?;
    #[cfg(target_arch = "wasm32")]
    let client = QuicClient::new()?;

    let session = client
        .connect("https://127.0.0.1:4433".parse().unwrap())
        .await?;
    info!("✅ Connected to server");

    // 3. Открываем стрим для чата
    let (reader, writer) = QuicStream::open_chat(&session, true).await?;
    info!("✅ Chat stream opened");

    let user_id = UserId::new_v4();
    let channel_id = ChannelId::new_v4();

    // Копируем для event_handler
    let event_user_id = user_id;
    let event_channel_id = channel_id;

    // 4. Запускаем обработчик стрима
    let handler_handle = tokio::spawn(async move {
        let handler = ChatStreamHandler::<ClientRole>::new(reader, writer, event_tx, cmd_rx);
        handler.run().await;
    });

    // 5. Поток для получения событий от сервера
    let event_handler = tokio::spawn(async move {
        while let Some(event) = event_rx.recv().await {
            match event {
                ChatEvent::MessageCreated(message) => {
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

    // 6. Отправляем команды через канал
    for i in 0..5 {
        let cmd = ChatCommand::Send {
            target: ChatTarget::Channel(channel_id),
            content: Bytes::copy_from_slice(format!("Hello from client! Message {}", i).as_bytes()),
            nonce: 1000 + i,
            reply_to: None,
        };
        let envelope = Envelope::new(cmd.service(), cmd.as_kind(), cmd);

        info!("📤 Sending message {}... (nonce: {})", i, 1000 + i);
        cmd_tx.send(envelope).unwrap();

        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    // Даем время на обработку последних сообщений
    tokio::time::sleep(Duration::from_secs(1)).await;

    // Ждем завершения обработчика (опционально)
    handler_handle.abort();
    event_handler.abort();

    info!("✅ Test completed");
    Ok(())
}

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

        // Создаем внутренний канал для событий от reader
        let (internal_tx, mut internal_rx) = mpsc::unbounded_channel::<Message<ChatEvent>>();

        // Забираем компоненты из self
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

        // Ждем завершения всех задач
        let _ = tokio::join!(reader_task, writer_task, processor_task);
        info!("Chat stream handler stopped");
    }
}
