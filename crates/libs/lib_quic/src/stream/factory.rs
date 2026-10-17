use crate::stream::{
    CHAT_MESSAGE_SIZE, CONTROL_MESSAGE_SIZE, FILE_MESSAGE_SIZE, HEADER_SIZE,
    NOTIFICATION_MESSAGE_SIZE, PRESENCE_MESSAGE_SIZE, VOICE_CONTROL_MESSAGE_SIZE,
};
use bytes::BytesMut;
use lib_crypto::random::Random;
use lib_protocol::{Encoder, MaskSize, StreamType, identifiers::StreamId};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use webtrans::quinn::quinn::{Connection, RecvStream, SendStream};

use super::{
    ChatStreamsPair, ControlStreamsPair, Error, FileStreamsPair, NotificationStreamsPair,
    PresenceStreamsPair, QuicStreamReader, QuicStreamWriter, ReadState, Result,
    VoiceControlStreamsPair,
};

pub struct QuicStream;

impl QuicStream {
    pub async fn accept_bi_with_type(
        connection: &Connection,
    ) -> Result<(StreamType, SendStream, RecvStream)> {
        let (send, mut recv) = connection
            .accept_bi()
            .await
            .map_err(|e| Error::ConnectionLost(e.to_string()))?;
        let stream_id = send.id();

        let mut type_buf = [0u8; std::mem::size_of::<MaskSize>()];
        match recv.read_exact(&mut type_buf).await {
            Ok(()) => {}
            Err(e) => return Err(Error::StreamReadFailed(e.to_string())),
        }

        let stream_type = StreamType::from_mask_bytes(&type_buf)?;

        tracing::debug!(
            "Accepted stream {:?} with type: {:?}",
            stream_id,
            stream_type
        );

        Ok((stream_type, send, recv))
    }

    pub async fn open_bi<const N: usize>(
        connection: &Connection,
        typ: StreamType,
        auto_flush: bool,
    ) -> Result<(QuicStreamReader<N>, QuicStreamWriter)> {
        if N != typ.buffer_size() {
            return Err(Error::InvalidBufferSize(format!(
                "Stream {:?} requires {} bytes buffer, but got {N}",
                typ,
                typ.buffer_size()
            )));
        }

        let (mut send, recv) = connection
            .open_bi()
            .await
            .map_err(|e| Error::ConnectionLost(e.to_string()))?;

        let type_bytes = typ.as_mask_bytes();
        send.write_all(&type_bytes)
            .await
            .map_err(|e| Error::StreamWriteFailed(e.to_string()))?;
        send.flush().await?;

        Self::from_parts(send, recv, typ, auto_flush)
    }

    pub fn from_parts<const N: usize>(
        send: SendStream,
        recv: RecvStream,
        typ: StreamType,
        auto_flush: bool,
    ) -> Result<(QuicStreamReader<N>, QuicStreamWriter)> {
        if N != typ.buffer_size() {
            return Err(Error::InvalidBufferSize(format!(
                "Stream {:?} requires {} bytes buffer, but got {N}",
                typ,
                typ.buffer_size()
            )));
        }

        let id = StreamId::rand();

        Ok((
            QuicStreamReader {
                id,
                recv,
                typ,
                buf: BytesMut::with_capacity(N + HEADER_SIZE),
                state: ReadState::NeedLength,
            },
            QuicStreamWriter {
                id,
                send,
                typ,
                encoder: Encoder::with_capacity(typ.buffer_size()),
                auto_flush,
            },
        ))
    }

    // --- Методы открытия (Client) ---

    pub async fn open_control(conn: &Connection, auto_flush: bool) -> Result<ControlStreamsPair> {
        Self::open_bi::<CONTROL_MESSAGE_SIZE>(conn, StreamType::Control, auto_flush).await
    }

    pub async fn open_chat(conn: &Connection, auto_flush: bool) -> Result<ChatStreamsPair> {
        Self::open_bi::<CHAT_MESSAGE_SIZE>(conn, StreamType::Chat, auto_flush).await
    }

    pub async fn open_file(conn: &Connection, auto_flush: bool) -> Result<FileStreamsPair> {
        Self::open_bi::<FILE_MESSAGE_SIZE>(conn, StreamType::File, auto_flush).await
    }

    pub async fn open_notification(
        conn: &Connection,
        auto_flush: bool,
    ) -> Result<NotificationStreamsPair> {
        Self::open_bi::<NOTIFICATION_MESSAGE_SIZE>(conn, StreamType::Notification, auto_flush).await
    }

    pub async fn open_presence(conn: &Connection, auto_flush: bool) -> Result<PresenceStreamsPair> {
        Self::open_bi::<PRESENCE_MESSAGE_SIZE>(conn, StreamType::Presence, auto_flush).await
    }

    pub async fn open_voice_control(
        conn: &Connection,
        auto_flush: bool,
    ) -> Result<VoiceControlStreamsPair> {
        Self::open_bi::<VOICE_CONTROL_MESSAGE_SIZE>(conn, StreamType::VoiceControl, auto_flush)
            .await
    }

    // --- Методы сборки из частей (Server) ---

    pub fn control_from_parts(
        send: SendStream,
        recv: RecvStream,
        auto_flush: bool,
    ) -> Result<ControlStreamsPair> {
        Self::from_parts::<CONTROL_MESSAGE_SIZE>(send, recv, StreamType::Control, auto_flush)
    }

    pub fn chat_from_parts(
        send: SendStream,
        recv: RecvStream,
        auto_flush: bool,
    ) -> Result<ChatStreamsPair> {
        Self::from_parts::<CHAT_MESSAGE_SIZE>(send, recv, StreamType::Chat, auto_flush)
    }

    pub fn file_from_parts(
        send: SendStream,
        recv: RecvStream,
        auto_flush: bool,
    ) -> Result<FileStreamsPair> {
        Self::from_parts::<FILE_MESSAGE_SIZE>(send, recv, StreamType::File, auto_flush)
    }

    pub fn notification_from_parts(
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
    }

    pub fn presence_from_parts(
        send: SendStream,
        recv: RecvStream,
        auto_flush: bool,
    ) -> Result<PresenceStreamsPair> {
        Self::from_parts::<PRESENCE_MESSAGE_SIZE>(send, recv, StreamType::Presence, auto_flush)
    }

    pub fn voice_control_from_parts(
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
    }
}
