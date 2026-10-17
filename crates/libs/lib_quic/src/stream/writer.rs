use crate::runtime::tokio;
use lib_protocol::{Encoder, Envelope, StreamType, identifiers::StreamId};
use serde::Serialize;
use tokio::io::AsyncWriteExt;
use webtrans::quinn::quinn::SendStream;

use crate::stream::HEADER_SIZE;

use super::{Error, Result};

pub struct QuicStreamWriter {
    pub(crate) id: StreamId,
    pub(crate) send: SendStream,
    pub(crate) typ: StreamType,
    pub(crate) encoder: Encoder,
    pub(crate) auto_flush: bool,
}

impl QuicStreamWriter {
    pub fn id(&self) -> StreamId {
        self.id
    }

    pub fn typ(&self) -> StreamType {
        self.typ
    }

    pub fn auto_flush(&self) -> bool {
        self.auto_flush
    }

    pub fn set_auto_flush(&mut self, value: bool) {
        self.auto_flush = value;
    }

    pub async fn send_message<T: Serialize>(&mut self, envelope: &Envelope<T>) -> Result<()> {
        let frame = self.encoder.encode_length_delimited(envelope)?;
        let max_len = self.typ.buffer_size();
        let payload_len = frame.len() - HEADER_SIZE;

        if payload_len > max_len {
            return Err(Error::MessageTooLarge(payload_len, max_len));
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

    pub async fn send_raw(&mut self, data: &[u8]) -> Result<()> {
        let len = data.len();
        let max_len = self.typ.buffer_size();

        if len > max_len {
            return Err(Error::MessageTooLarge(len, max_len));
        }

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

    pub async fn flush(&mut self) -> Result<()> {
        self.send.flush().await?;
        Ok(())
    }
}
