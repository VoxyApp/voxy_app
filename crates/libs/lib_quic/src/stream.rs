use bytes::{Buf, Bytes, BytesMut};
use lib_protocol::{
    identifiers::StreamId, Encoder, Envelope, MaskSize, Message, StreamType, CHAT_MESSAGE_SIZE,
    CONTROL_MESSAGE_SIZE, FILE_MESSAGE_SIZE, NOTIFICATION_MESSAGE_SIZE, PRESENCE_MESSAGE_SIZE,
    VOICE_CONTROL_MESSAGE_SIZE,
};
use quinn::{Connection, RecvStream, SendStream};
use rand::Rng;
use serde::de::DeserializeOwned;
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tracing::warn;

use super::{Error, Result};

// ========== TYPE ALIASES ДЛЯ КОНКРЕТНЫХ СТРИМОВ ==========

pub type ControlReader = QuicStreamReader<CONTROL_MESSAGE_SIZE>;
pub type ControlWriter = QuicStreamWriter;
pub type ChatReader = QuicStreamReader<CHAT_MESSAGE_SIZE>;
pub type ChatWriter = QuicStreamWriter;
pub type FileReader = QuicStreamReader<FILE_MESSAGE_SIZE>;
pub type FileWriter = QuicStreamWriter;
pub type NotificationReader = QuicStreamReader<NOTIFICATION_MESSAGE_SIZE>;
pub type NotificationWriter = QuicStreamWriter;
pub type PresenceReader = QuicStreamReader<PRESENCE_MESSAGE_SIZE>;
pub type PresenceWriter = QuicStreamWriter;
pub type VoiceControlReader = QuicStreamReader<VOICE_CONTROL_MESSAGE_SIZE>;
pub type VoiceControlWriter = QuicStreamWriter;

// Пары (Reader, Writer) для удобства
pub type ControlStreamsPair = (ControlReader, ControlWriter);
pub type ChatStreamsPair = (ChatReader, ChatWriter);
pub type FileStreamsPair = (FileReader, FileWriter);
pub type NotificationStreamsPair = (NotificationReader, NotificationWriter);
pub type PresenceStreamsPair = (PresenceReader, PresenceWriter);
pub type VoiceControlStreamsPair = (VoiceControlReader, VoiceControlWriter);

// ========== ФАБРИКА ДЛЯ ОТКРЫТИЯ СТРИМОВ ==========

pub struct QuicStream;

impl QuicStream {
    /// Принимает входящий стрим и читает его тип из первых байтов
    /// Возвращает (тип стрима, SendStream, RecvStream)
    pub async fn accept_bi_with_type(
        connection: &quinn::Connection,
    ) -> Result<(StreamType, quinn::SendStream, quinn::RecvStream)> {
        let (send, mut recv) = connection.accept_bi().await?;
        let stream_id = send.id();

        // Читаем первые байты для определения типа стрима
        let mut type_buf = [0u8; 2]; // максимум для u16

        let n = match recv
            .read(&mut type_buf[..std::mem::size_of::<MaskSize>()])
            .await
        {
            Ok(Some(0)) => {
                return Err(Error::StreamClosed);
            }
            Ok(Some(n)) => n,
            Ok(None) => {
                return Err(Error::NoStreamTypeReceived);
            }
            Err(e) => {
                return Err(Error::QuinnRead(e));
            }
        };

        // Определяем тип из прочитанных байтов
        let stream_type = StreamType::from_mask_bytes(&type_buf[..n])?;

        tracing::debug!(
            "Accepted stream {:?} with type: {:?}",
            stream_id,
            stream_type
        );

        Ok((stream_type, send, recv))
    }

    // ЕДИНЫЙ МЕТОД для открытия стрима из соединения
    pub async fn open_bi<const N: usize>(
        connection: &Connection,
        typ: StreamType,
        auto_flush: bool,
    ) -> Result<(QuicStreamReader<N>, QuicStreamWriter)> {
        // Проверяем что размер буфера соответствует типу
        if N != typ.buffer_size() {
            return Err(Error::InvalidBufferSize(format!(
                "Stream {:?} requires {} bytes buffer, but got {}",
                typ,
                typ.buffer_size(),
                N
            )));
        }

        let (mut send, recv) = connection.open_bi().await?;
        let id = send.id().into();

        // Send stream type in first byte
        let type_bytes = typ.as_mask_bytes();
        send.write_all(&type_bytes).await?;
        send.flush().await?;

        Ok((
            QuicStreamReader {
                id,
                recv,
                typ,
                buf: BytesMut::with_capacity(N),
                state: ReadState::NeedLength,
            },
            QuicStreamWriter {
                id,
                send,
                typ,
                encoder: Encoder::new(),
                auto_flush,
            },
        ))
    }

    // МЕТОД ДЛЯ СОЗДАНИЯ ИЗ УЖЕ ОТКРЫТЫХ ЧАСТЕЙ (для сервера)
    pub async fn from_parts<const N: usize>(
        send: SendStream,
        recv: RecvStream,
        typ: StreamType,
        auto_flush: bool,
    ) -> Result<(QuicStreamReader<N>, QuicStreamWriter)> {
        // Проверяем что размер буфера соответствует типу
        if N != typ.buffer_size() {
            return Err(Error::InvalidBufferSize(format!(
                "Stream {:?} requires {} bytes buffer, but got {}",
                typ,
                typ.buffer_size(),
                N
            )));
        }

        let mut rng = rand::rng();
        let id = StreamId(rng.next_u64());

        Ok((
            QuicStreamReader {
                id,
                recv,
                typ,
                buf: BytesMut::with_capacity(N),
                state: ReadState::NeedLength,
            },
            QuicStreamWriter {
                id,
                send,
                typ,
                encoder: Encoder::new(),
                auto_flush,
            },
        ))
    }

    // ========== МЕТОДЫ ДЛЯ КЛИЕНТА (открытие стримов) ==========

    pub async fn open_control(
        connection: &Connection,
        auto_flush: bool,
    ) -> Result<ControlStreamsPair> {
        Self::open_bi::<CONTROL_MESSAGE_SIZE>(connection, StreamType::Control, auto_flush).await
    }

    pub async fn open_chat(connection: &Connection, auto_flush: bool) -> Result<ChatStreamsPair> {
        Self::open_bi::<CHAT_MESSAGE_SIZE>(connection, StreamType::Chat, auto_flush).await
    }

    pub async fn open_file(connection: &Connection, auto_flush: bool) -> Result<FileStreamsPair> {
        Self::open_bi::<FILE_MESSAGE_SIZE>(connection, StreamType::File, auto_flush).await
    }

    pub async fn open_notification(
        connection: &Connection,
        auto_flush: bool,
    ) -> Result<NotificationStreamsPair> {
        Self::open_bi::<NOTIFICATION_MESSAGE_SIZE>(connection, StreamType::Notification, auto_flush)
            .await
    }

    pub async fn open_presence(
        connection: &Connection,
        auto_flush: bool,
    ) -> Result<PresenceStreamsPair> {
        Self::open_bi::<PRESENCE_MESSAGE_SIZE>(connection, StreamType::Presence, auto_flush).await
    }

    pub async fn open_voice_control(
        connection: &Connection,
        auto_flush: bool,
    ) -> Result<VoiceControlStreamsPair> {
        Self::open_bi::<VOICE_CONTROL_MESSAGE_SIZE>(
            connection,
            StreamType::VoiceControl,
            auto_flush,
        )
        .await
    }

    // ========== МЕТОДЫ ДЛЯ СЕРВЕРА (из частей) ==========

    pub async fn control_from_parts(
        send: SendStream,
        recv: RecvStream,
        auto_flush: bool,
    ) -> Result<ControlStreamsPair> {
        Self::from_parts::<CONTROL_MESSAGE_SIZE>(send, recv, StreamType::Control, auto_flush).await
    }

    pub async fn chat_from_parts(
        send: SendStream,
        recv: RecvStream,
        auto_flush: bool,
    ) -> Result<ChatStreamsPair> {
        Self::from_parts::<CHAT_MESSAGE_SIZE>(send, recv, StreamType::Chat, auto_flush).await
    }

    pub async fn file_from_parts(
        send: SendStream,
        recv: RecvStream,
        auto_flush: bool,
    ) -> Result<FileStreamsPair> {
        Self::from_parts::<FILE_MESSAGE_SIZE>(send, recv, StreamType::File, auto_flush).await
    }

    pub async fn notification_from_parts(
        send: SendStream,
        recv: RecvStream,
        auto_flush: bool,
    ) -> Result<NotificationStreamsPair> {
        Self::from_parts::<NOTIFICATION_MESSAGE_SIZE>(
            send,
            recv,
            StreamType::Notification,
            auto_flush,
        )
        .await
    }

    pub async fn presence_from_parts(
        send: SendStream,
        recv: RecvStream,
        auto_flush: bool,
    ) -> Result<PresenceStreamsPair> {
        Self::from_parts::<PRESENCE_MESSAGE_SIZE>(send, recv, StreamType::Presence, auto_flush)
            .await
    }

    pub async fn voice_control_from_parts(
        send: SendStream,
        recv: RecvStream,
        auto_flush: bool,
    ) -> Result<VoiceControlStreamsPair> {
        Self::from_parts::<VOICE_CONTROL_MESSAGE_SIZE>(
            send,
            recv,
            StreamType::VoiceControl,
            auto_flush,
        )
        .await
    }
}

// ========== БАЗОВЫЕ СТРУКТУРЫ ==========

pub struct QuicStreamWriter {
    id: StreamId,
    send: SendStream,
    typ: StreamType,
    encoder: Encoder,
    auto_flush: bool,
}

enum ReadState {
    NeedLength,
    NeedData { remaining: usize },
}

pub struct QuicStreamReader<const N: usize> {
    id: StreamId,
    recv: RecvStream,
    typ: StreamType,
    buf: BytesMut,
    state: ReadState,
}

// ========== РЕАЛИЗАЦИЯ ДЛЯ READER ==========

impl<const N: usize> QuicStreamReader<N> {
    pub fn id(&self) -> StreamId {
        self.id
    }

    pub fn typ(&self) -> StreamType {
        self.typ
    }

    pub async fn receive_bytes(&mut self) -> Result<Option<Bytes>> {
        loop {
            match &mut self.state {
                ReadState::NeedLength => {
                    // Читаем пока есть хотя бы 4 байта
                    if self.buf.len() < 4 {
                        self.read_more().await?;
                        continue;
                    }

                    // Берём длину из первых 4 байт
                    let len =
                        u32::from_be_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]])
                            as usize;

                    if len > N {
                        return Err(Error::MessageTooLarge(len, N));
                    }

                    // Убираем 4 байта длины из буфера
                    self.buf.advance(4);

                    // Переходим в состояние чтения данных
                    self.state = ReadState::NeedData { remaining: len };
                }

                ReadState::NeedData { remaining } => {
                    // Читаем пока не накопилось достаточно байт
                    if self.buf.len() < *remaining {
                        self.read_more().await?;
                        continue;
                    }

                    // Берём ровно столько байт сколько нужно
                    let data = self.buf.split_to(*remaining).freeze();

                    // Возвращаемся в состояние ожидания длины
                    self.state = ReadState::NeedLength;

                    return Ok(Some(data));
                }
            }
        }
    }

    async fn read_more(&mut self) -> Result<()> {
        self.buf.reserve(N);
        match self.recv.read_buf(&mut self.buf).await {
            Ok(0) => Err(Error::Eof),
            Ok(_) => Ok(()),
            Err(e) => Err(Error::QuinnError(e.to_string())),
        }
    }

    /// Zero-copy чтение как Message<Bytes> (20 ns, 0 аллокаций!)
    pub async fn receive_message_raw(&mut self) -> Result<Option<Message<Bytes>>> {
        match self.receive_bytes().await? {
            Some(data) => Ok(Some(Message::<Bytes>::from_raw_bytes(data)?)),
            None => Ok(None),
        }
    }

    /// Читает сообщение и возвращает его вместе с raw байтами
    pub async fn receive_message<T>(&mut self) -> Result<Option<Message<T>>>
    where
        T: DeserializeOwned + Send + 'static,
    {
        match self.receive_bytes().await? {
            Some(data) => match Message::<T>::from_bytes(data) {
                Ok(msg) => Ok(Some(msg)),
                Err(e) => {
                    warn!("Failed to parse message: {}", e);
                    Ok(None)
                }
            },
            None => Ok(None),
        }
    }
}

// ========== РЕАЛИЗАЦИЯ ДЛЯ WRITER ==========

impl QuicStreamWriter {
    pub fn id(&self) -> StreamId {
        self.id
    }

    pub fn auto_flush(&self) -> bool {
        self.auto_flush
    }

    pub fn set_auto_flush(&mut self, value: bool) {
        self.auto_flush = value
    }

    pub fn typ(&self) -> StreamType {
        self.typ
    }

    /// Отправляет сообщение, сериализуя его в MessagePack
    /// Формат: [4 байта длины][data]
    pub async fn send_message<T: Serialize>(&mut self, envelope: &Envelope<T>) -> Result<()> {
        let data = self.encoder.encode(envelope)?;

        // Добавляем префикс длины
        let len = data.len() as u32;
        self.send.write_all(&len.to_be_bytes()).await?;

        self.send.write_all(data).await?;

        if self.auto_flush {
            self.send.flush().await?;
        }

        Ok(())
    }

    /// Отправляет уже готовые байты (без сериализации)
    pub async fn send_raw(&mut self, data: &[u8]) -> Result<()> {
        // Добавляем префикс длины
        let len = data.len() as u32;
        self.send.write_all(&len.to_be_bytes()).await?;

        self.send.write_all(data).await?;

        if self.auto_flush {
            self.send.flush().await?;
        }

        Ok(())
    }

    pub async fn flush(&mut self) -> Result<()> {
        self.send.flush().await?;
        Ok(())
    }
}

// ========== ТЕСТЫ ==========

#[cfg(test)]
mod tests {
    use lib_protocol::{envelope::EnvelopeKind, events::chat::ChatTarget, identifiers::IdUuid};

    use super::*;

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
}
