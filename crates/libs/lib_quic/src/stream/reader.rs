//! Typed reader over a QUIC receive stream.
//!
//! Wire format per message: `[len: u32 BE][payload: len bytes]`.
//! `K::SIZE` bounds `len`; larger messages are rejected with
//! `Error::MessageTooLarge` before any allocation is done for them.
//!
//! The reader is stateful: `ReadState` tracks whether the next chunk of bytes
//! from the wire is a length prefix or a payload body. `receive_bytes` drives
//! the state machine until a full message is available or the stream ends.

use super::{Error, QuicStreamKind, Result};
use crate::stream::{HEADER_SIZE, Kind};
use bytes::{Buf, Bytes, BytesMut};
use lib_protocol::{Message, envelope::EnvelopePayload, identifiers::StreamId};
use serde::de::DeserializeOwned;
use std::marker::PhantomData;
use tracing::warn;
use webtrans::RecvStream;

/// Reader state machine.
///
/// `NeedLength`  — next `HEADER_SIZE` bytes on the wire are a `u32 BE` length.
/// `NeedData`    — next `remaining` bytes are the payload body.
#[derive(Debug)]
pub enum ReadState {
    NeedLength,
    NeedData { remaining: usize },
}

/// Typed reader for a stream of kind `K`.
///
/// `K::SIZE` is the maximum payload length per message. Anything larger
/// returned by the peer is rejected before we accept it into the buffer.
pub struct QuicStreamReader<K: QuicStreamKind> {
    /// Stream id, mirrored from the wire prefix. Caller-facing via [`id()`].
    pub(crate) id: StreamId,

    /// Raw QUIC receive half.
    pub(crate) recv: RecvStream,

    /// Accumulator: bytes read from `recv` but not yet consumed by a message.
    pub(crate) buf: BytesMut,

    /// Current state of the framing state machine.
    pub(crate) state: ReadState,

    /// Phantom: we are typed by `K` but do not store a `K` value.
    _kind: PhantomData<K>,
}

impl<K: QuicStreamKind> QuicStreamReader<K> {
    /// Max buffer capacity: one full payload (`K::SIZE`) plus the length
    /// prefix (`HEADER_SIZE`). Reserved once, reused across messages.
    const TOTAL_CAPACITY: usize = K::SIZE + HEADER_SIZE;

    pub(crate) fn new(id: StreamId, recv: RecvStream) -> Self {
        Self {
            id,
            recv,
            buf: BytesMut::with_capacity(Self::TOTAL_CAPACITY),
            state: ReadState::NeedLength,
            _kind: PhantomData,
        }
    }

    /// Stream id from the wire prefix.
    pub const fn id(&self) -> StreamId {
        self.id
    }

    /// Wire kind discriminant of this stream (`K::KIND`).
    ///
    /// Useful for logging / routing without re-reading `K`.
    pub const fn kind(&self) -> Kind {
        K::KIND
    }

    /// Read one framed message and return its payload bytes.
    ///
    /// Returns `Ok(None)` on clean EOF (peer sent FIN between messages).
    /// Returns `Err(Error::MessageTooLarge)` if the peer claims a payload
    /// larger than `K::SIZE`, without buffering the oversized payload.
    pub async fn receive_bytes(&mut self) -> Result<Option<Bytes>> {
        loop {
            match &mut self.state {
                ReadState::NeedLength => {
                    // Need a full u32 BE length prefix before we can proceed.
                    if self.buf.len() < HEADER_SIZE {
                        self.read_more().await?;
                        continue;
                    }

                    let len =
                        u32::from_be_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]])
                            as usize;

                    // Reject before allocating/buffering the body.
                    if len > K::SIZE {
                        return Err(Error::MessageTooLarge(len, K::SIZE));
                    }

                    self.buf.advance(HEADER_SIZE);
                    self.state = ReadState::NeedData { remaining: len };
                }
                ReadState::NeedData { remaining } => {
                    // Wait until the full body is buffered.
                    if self.buf.len() < *remaining {
                        self.read_more().await?;
                        continue;
                    }

                    // Take the body out, reset to expecting a new length prefix.
                    let data = self.buf.split_to(*remaining).freeze();
                    self.state = ReadState::NeedLength;
                    return Ok(Some(data));
                }
            }
        }
    }

    /// Pull more bytes from the wire into `buf`.
    ///
    /// Returns `Error::Eof` on clean stream close. Caller (state machine)
    /// distinguishes "need more data" from "stream is gone".
    async fn read_more(&mut self) -> Result<()> {
        #[allow(unused)]
        use lib_utils::runtime::AsyncReadExt;

        // Reserve in bulk so reads do not repeatedly reallocate.
        if self.buf.capacity() < Self::TOTAL_CAPACITY {
            self.buf.reserve(Self::TOTAL_CAPACITY - self.buf.len());
        }

        match self.recv.read_buf(&mut self.buf).await {
            // wasm returns `Option<usize>`; native returns `usize`.
            #[cfg(target_arch = "wasm32")]
            Ok(Some(0)) => Err(Error::Eof),

            #[cfg(not(target_arch = "wasm32"))]
            Ok(0) => Err(Error::Eof),

            Ok(_) => Ok(()),
            Err(e) => Err(Error::StreamReadFailed(e.to_string())),
        }
    }

    /// Read one framed message and return it as `Message<Bytes>` (payload untouched).
    ///
    /// Useful when the caller wants to deserialize in a different layer.
    pub async fn receive_message_raw(&mut self) -> Result<Option<Message<Bytes>>> {
        match self.receive_bytes().await? {
            Some(data) => Ok(Some(Message::<Bytes>::from_raw_bytes(data)?)),
            None => Ok(None),
        }
    }

    /// Read one framed message and deserialize it as `Message<T>`.
    ///
    /// Deserialize errors are logged and turned into `Ok(None)` — the reader
    /// stays usable, the caller just sees "no message this round". If you
    /// need to surface decode errors to the caller, use [`receive_message_raw`]
    /// and deserialize yourself.
    pub async fn receive_message<T>(&mut self) -> Result<Option<Message<T>>>
    where
        T: EnvelopePayload,
    {
        match self.receive_bytes().await? {
            Some(data) => match Message::<T>::from_bytes(data) {
                Ok(msg) => Ok(Some(msg)),
                Err(e) => {
                    warn!("Failed to parse message: {e}");
                    Ok(None)
                }
            },
            None => Ok(None),
        }
    }
}
