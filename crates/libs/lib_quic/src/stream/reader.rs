use super::{Error, Result};
use crate::stream::HEADER_SIZE;
use bytes::{Buf, Bytes, BytesMut};
use lib_protocol::{Message, StreamType, envelope::EnvelopePayload, identifiers::StreamId};
use serde::de::DeserializeOwned;
use tracing::warn;
use webtrans::RecvStream;

#[derive(Debug)]
pub enum ReadState {
    NeedLength,
    NeedData { remaining: usize },
}

pub struct QuicStreamReader<const N: usize> {
    pub(crate) id: StreamId,
    pub(crate) recv: RecvStream,
    pub(crate) typ: StreamType,
    pub(crate) buf: BytesMut,
    pub(crate) state: ReadState,
}

impl<const N: usize> QuicStreamReader<N> {
    const TOTAL_CAPACITY: usize = N + HEADER_SIZE;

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
                    if self.buf.len() < HEADER_SIZE {
                        self.read_more().await?;
                        continue;
                    }

                    let len =
                        u32::from_be_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]])
                            as usize;

                    if len > N {
                        return Err(Error::MessageTooLarge(len, N));
                    }

                    self.buf.advance(HEADER_SIZE);
                    self.state = ReadState::NeedData { remaining: len };
                }
                ReadState::NeedData { remaining } => {
                    if self.buf.len() < *remaining {
                        self.read_more().await?;
                        continue;
                    }

                    let data = self.buf.split_to(*remaining).freeze();
                    self.state = ReadState::NeedLength;
                    return Ok(Some(data));
                }
            }
        }
    }

    async fn read_more(&mut self) -> Result<()> {
        #[allow(unused)]
        use lib_utils::runtime::AsyncReadExt;

        if self.buf.capacity() < Self::TOTAL_CAPACITY {
            self.buf.reserve(Self::TOTAL_CAPACITY - self.buf.len());
        }

        match self.recv.read_buf(&mut self.buf).await {
            #[cfg(target_arch = "wasm32")]
            Ok(Some(0)) => Err(Error::Eof),

            #[cfg(not(target_arch = "wasm32"))]
            Ok(0) => Err(Error::Eof),

            Ok(_) => Ok(()),
            Err(e) => Err(Error::StreamReadFailed(e.to_string())),
        }
    }

    pub async fn receive_message_raw(&mut self) -> Result<Option<Message<Bytes>>> {
        match self.receive_bytes().await? {
            Some(data) => Ok(Some(Message::<Bytes>::from_raw_bytes(data)?)),
            None => Ok(None),
        }
    }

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
