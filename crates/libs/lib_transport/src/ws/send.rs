use bytes::Bytes;

use crate::ws::WsOutTx;
use crate::{Error, Result, StreamSend};

use super::WsMsg;

/// Send-половина WS-соединения.
///
/// Хендл над очередью движка: ни одного типа wtx внутри, Send тривиален.
pub struct WsSend {
    tx: WsOutTx,
}

impl WsSend {
    pub(crate) fn new(tx: WsOutTx) -> Self {
        Self { tx }
    }
}

impl StreamSend for WsSend {
    /// Отдаёт данные движку целиком — чанкование в одном месте, в движке.
    async fn write_all(&mut self, data: &[u8]) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        let data = Bytes::copy_from_slice(data);
        self.tx
            .send(WsMsg::Data { data })
            .await
            .map_err(|_| Error::StreamWriteFailed("ws engine dropped".into()))
    }

    /// Flush = подтверждение движка, что все отправленные до него данные
    /// записаны в сокет.
    async fn flush(&mut self) -> Result<()> {
        let (ack_tx, ack_rx) = crossfire::oneshot::oneshot();
        self.tx
            .send(WsMsg::Flush { ack: ack_tx })
            .await
            .map_err(|_| Error::StreamWriteFailed("ws engine dropped".into()))?;
        ack_rx
            .await
            .map_err(|_| Error::StreamWriteFailed("ws engine dropped".into()))?
    }

    /// Close-кадр с кодом закрытия = закрытие WS-соединения.
    ///
    /// Sync-контекст: уходит fire-and-forget через `try_send`. FIFO канала
    /// гарантирует, что Close уйдёт после всех ранее отправленных данных.
    /// При забитой очереди Close не пролезет — соединение умрёт по TCP drop,
    /// что эквивалентно QUIC-reset с потерянным пакетом.
    fn reset(&mut self, code: u32) -> Result<()> {
        self.tx
            .try_send(WsMsg::Close { code })
            .map_err(|_| Error::StreamWriteFailed("ws engine dropped or queue full".into()))
    }
}
