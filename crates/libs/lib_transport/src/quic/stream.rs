//! QUIC stream half wrappers.
//!
//! Обёртки над webtrans-половинами: реализуют `StreamSend` / `StreamRecv`
//! ядра. Здесь же — единственное место с wasm-развилкой чтения и маппингом
//! ошибок webtrans в `Error::Stream*`.

use crate::runtime::{AsyncReadExt, AsyncWriteExt};
use crate::traits::{StreamRecv, StreamSend};
use crate::{Error, Result};
use bytes::BytesMut;
use webtrans::{RecvStream, SendStream};

/// Send-половина QUIC-стрима.
pub struct QuicStreamSend(pub(crate) SendStream);

impl QuicStreamSend {
    pub(crate) const fn new(inner: SendStream) -> Self {
        Self(inner)
    }
}

impl StreamSend for QuicStreamSend {
    async fn write_all(&mut self, data: &[u8]) -> Result<()> {
        AsyncWriteExt::write_all(&mut self.0, data)
            .await
            .map_err(|e| Error::StreamWriteFailed(e.to_string()))?;

        Ok(())
    }

    async fn flush(&mut self) -> Result<()> {
        AsyncWriteExt::flush(&mut self.0)
            .await
            .map_err(|e| Error::StreamWriteFailed(e.to_string()))?;

        Ok(())
    }

    fn reset(&mut self, code: u32) -> Result<()> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            SendStream::reset(&mut self.0, code)
                .map_err(|e| Error::StreamWriteFailed(e.to_string()))
        }

        #[cfg(target_arch = "wasm32")]
        {
            SendStream::reset(&mut self.0, &code.to_string());
            Ok(())
        }
    }
}

/// Recv-половина QUIC-стрима.
pub struct QuicStreamRecv(pub(crate) RecvStream);

impl QuicStreamRecv {
    pub(crate) const fn new(inner: RecvStream) -> Self {
        Self(inner)
    }
}

impl StreamRecv for QuicStreamRecv {
    async fn read_buf(&mut self, dst: &mut BytesMut) -> Result<usize> {
        #[cfg(target_arch = "wasm32")]
        {
            match RecvStream::read_buf(&mut self.0, dst).await {
                // Some(0) / None = FIN — нормализуем в контракт ядра: Ok(0).
                Ok(Some(0)) | Ok(None) => Ok(0),
                Ok(Some(n)) => Ok(n),
                Err(e) => Err(Error::StreamReadFailed(e.to_string())),
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            match RecvStream::read_buf(&mut self.0, dst).await {
                Ok(0) => Ok(0),
                Ok(n) => Ok(n),
                Err(e) => Err(Error::StreamReadFailed(e.to_string())),
            }
        }
    }

    async fn read_exact(&mut self, dst: &mut [u8]) -> Result<()> {
        match AsyncReadExt::read_exact(&mut self.0, dst).await {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Err(Error::Eof),
            Err(e) => Err(Error::StreamReadFailed(e.to_string())),
        }
    }

    fn stop(&mut self, code: u32) -> Result<()> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            RecvStream::stop(&mut self.0, code).map_err(|e| Error::StreamReadFailed(e.to_string()))
        }

        #[cfg(target_arch = "wasm32")]
        {
            RecvStream::stop(&mut self.0, &code.to_string());
            Ok(())
        }
    }
}
