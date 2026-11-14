//! Typed writer over a QUIC send stream.
//!
//! Wire format per message: `[len: u32 BE][payload: len bytes]`.
//! `K::SIZE` bounds `len`; larger messages are rejected before they touch
//! the wire, so a peer never sees a truncated or oversized frame.

use super::{Error, QuicStreamKind, Result};
use crate::stream::HEADER_SIZE;
use crate::{runtime::*, stream::Kind};
use lib_protocol::{Encoder, Envelope, identifiers::StreamId};
use serde::Serialize;
use std::marker::PhantomData;
use webtrans::SendStream;

/// Typed writer for a stream of kind `K`.
///
/// `K::SIZE` is the maximum payload length per message. Anything larger is
/// rejected with `Error::MessageTooLarge` before it reaches the wire.
pub struct QuicStreamWriter<K: QuicStreamKind> {
    /// Stream id, mirrored from the wire prefix. Caller-facing via [`id()`].
    pub(crate) id: StreamId,

    /// Raw QUIC send half.
    pub(crate) send: SendStream,

    /// Encoder reused across messages (pre-sized to `K::SIZE + HEADER_SIZE`).
    pub(crate) encoder: Encoder,

    /// If `true`, call `flush()` after every message. Saves round-trips at the
    /// cost of throughput; disabled for batched or media-adjacent paths.
    pub(crate) auto_flush: bool,

    /// Phantom: we are typed by `K` but do not store a `K` value.
    _kind: PhantomData<K>,
}

impl<K: QuicStreamKind> QuicStreamWriter<K> {
    /// Max buffer capacity: one full payload (`K::SIZE`) plus the length
    /// prefix (`HEADER_SIZE`). Pre-sized so the encoder never reallocates.
    const TOTAL_CAPACITY: usize = K::SIZE + HEADER_SIZE;

    pub(crate) fn new(id: StreamId, send: SendStream, auto_flush: bool) -> Self {
        Self {
            id,
            send,
            encoder: Encoder::with_capacity(Self::TOTAL_CAPACITY),
            auto_flush,
            _kind: PhantomData,
        }
    }

    /// Stream id from the wire prefix.
    pub const fn id(&self) -> StreamId {
        self.id
    }

    /// Wire kind discriminant of this stream (`K::KIND`).
    pub const fn kind(&self) -> Kind {
        K::KIND
    }

    /// Whether the writer flushes after every message.
    pub const fn auto_flush(&self) -> bool {
        self.auto_flush
    }

    /// Toggle auto-flush at runtime. Takes effect on the next `send_*`.
    pub const fn set_auto_flush(&mut self, value: bool) {
        self.auto_flush = value;
    }

    /// Serialize `envelope` with a length prefix and write it to the wire.
    ///
    /// Errors:
    /// - `MessageTooLarge` if the encoded payload exceeds `K::SIZE`
    ///   (frame is built first, so the encoder does allocate; the check
    ///   is a safety net — size discipline is the caller's responsibility).
    /// - `StreamWriteFailed` on QUIC write errors.
    pub async fn send_message<T: Serialize>(&mut self, envelope: &Envelope<T>) -> Result<()> {
        // `encode_length_delimited` prepends `HEADER_SIZE` bytes, hence subtract.
        let frame = self.encoder.encode_length_delimited(envelope)?;
        let payload_len = frame.len() - HEADER_SIZE;

        if payload_len > K::SIZE {
            return Err(Error::MessageTooLarge(payload_len, K::SIZE));
        }

        self.send
            .write_all(frame)
            .await
            .map_err(|e| Error::StreamWriteFailed(e.to_string()))?;

        if self.auto_flush {
            self.send.flush().await?;
        }

        Ok(())
    }

    /// Write pre-serialized bytes with a length prefix.
    ///
    /// Payload > `K::SIZE` is rejected **before** any bytes hit the wire,
    /// unlike `send_message` (which serializes first).
    pub async fn send_raw(&mut self, data: &[u8]) -> Result<()> {
        let len = data.len();

        if len > K::SIZE {
            return Err(Error::MessageTooLarge(len, K::SIZE));
        }

        // Write length prefix and payload as two calls. QUIC stream
        // implementations may coalesce, so this is still one wire write
        // for typical small messages.
        let len_u32 = len as u32;
        self.send
            .write_all(&len_u32.to_be_bytes())
            .await
            .map_err(|e| Error::StreamWriteFailed(e.to_string()))?;

        self.send
            .write_all(data)
            .await
            .map_err(|e| Error::StreamWriteFailed(e.to_string()))?;

        if self.auto_flush {
            self.send.flush().await?;
        }

        Ok(())
    }

    /// Flush any buffered bytes. No-op for `auto_flush = true` callers,
    /// but safe to call unconditionally.
    pub async fn flush(&mut self) -> Result<()> {
        self.send.flush().await?;
        Ok(())
    }
}
