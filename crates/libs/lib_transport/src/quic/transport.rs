//! QUIC transport wrapper.
//!
//! `QuicTransport` держит сессию webtrans и реализует `Transport` ядра.
//! Реализует только `*_inner` — остальное приходит из default'ов трейта.

use super::stream::{QuicStreamRecv, QuicStreamSend};
use crate::stream::reset_code;
use crate::traits::{DatagramTransport, StreamTransport};
use crate::{Error, Result};
use bytes::Bytes;
use webtrans::Session;

/// QUIC/WebTransport реализация `Transport`.
#[derive(Clone)]
pub struct QuicTransport {
    pub(crate) session: Session,
}

impl QuicTransport {
    pub(crate) fn new(session: Session) -> Self {
        Self { session }
    }

    /// Для мест, где нужен сырой дескриптор (датаграммы и прочее,
    /// что не покрыто трейтом ядра).
    pub fn session(&self) -> &Session {
        &self.session
    }
}

impl StreamTransport for QuicTransport {
    type Send = QuicStreamSend;
    type Recv = QuicStreamRecv;

    async fn open_bi_inner(&self) -> Result<(Self::Send, Self::Recv)> {
        let (send, recv) = self
            .session
            .open_bi()
            .await
            .map_err(|e| Error::ConnectionLost(e.to_string()))?;

        Ok((QuicStreamSend::new(send), QuicStreamRecv::new(recv)))
    }

    async fn open_uni_inner(&self) -> Result<Self::Send> {
        self.session
            .open_uni()
            .await
            .map_err(|e| Error::ConnectionLost(e.to_string()))
            .map(QuicStreamSend::new)
    }

    async fn accept_bi_inner(&self) -> Result<(Self::Send, Self::Recv)> {
        let (send, recv) = self
            .session
            .accept_bi()
            .await
            .map_err(|e| Error::ConnectionLost(e.to_string()))?;

        Ok((QuicStreamSend::new(send), QuicStreamRecv::new(recv)))
    }

    async fn accept_uni_inner(&self) -> Result<Self::Recv> {
        self.session
            .accept_uni()
            .await
            .map_err(|e| Error::ConnectionLost(e.to_string()))
            .map(QuicStreamRecv::new)
    }

    async fn close(&self, reset_code: u32, reason: &str) -> Result<()> {
        // QUIC application error code 0 = Normal Closure.
        #[cfg(not(target_arch = "wasm32"))]
        self.session.close(reset_code, reason.as_bytes());

        #[cfg(target_arch = "wasm32")]
        self.session.close(reset_code, reason);

        Ok(())
    }
}

impl DatagramTransport for QuicTransport {
    async fn send_datagram_inner(&self, data: Bytes) -> Result<()> {
        #[cfg(not(target_arch = "wasm32"))]
        let sent = self.session.send_datagram(data);

        #[cfg(target_arch = "wasm32")]
        let sent = self.session.send_datagram(data).await;

        sent.map_err(|e| Error::DatagramSendFailed(e.to_string()))
    }

    async fn receive_datagram_inner(&self) -> Result<Bytes> {
        #[cfg(not(target_arch = "wasm32"))]
        let dtg = self.session.read_datagram().await;

        #[cfg(target_arch = "wasm32")]
        let dtg = self.session.recv_datagram().await;

        dtg.map_err(|e| Error::DatagramRecvFailed(e.to_string()))
    }
}
