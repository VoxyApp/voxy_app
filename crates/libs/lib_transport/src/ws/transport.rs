//! WS-транспорт ядра: хендлы на единственный дуплексный поток соединения.

use super::WsMsg;
use super::recv::WsRecv;
use super::send::WsSend;
use crate::traits::{DatagramTransport, StreamTransport};
use crate::ws::{WsInRx, WsOutTx};
use crate::{Error, Result};

/// WS реализация `Transport`.
///
/// Клонируемый хендл: `MAsyncTx` (mpsc к движку) и `MAsyncRx` (mpmc от
/// движка) Clone. Все клоны делят одно WS-соединение. Движок соединения
/// дрейвится стороной, создавшей транспорт (см. `create_ws`) — не здесь.
#[derive(Clone)]
pub struct WsTransport {
    /// Очередь к движку: данные и Close.
    tx: WsOutTx,
    /// Хендл входящего потока: каждый новый recv клонирует его.
    in_rx: WsInRx,
}

impl WsTransport {
    pub(crate) fn new(tx: WsOutTx, in_rx: WsInRx) -> Self {
        Self { tx, in_rx }
    }
}

impl StreamTransport for WsTransport {
    type Send = WsSend;
    type Recv = WsRecv;

    /// Новый «би-стрим»: клон писателя + клон читателя входящего потока.
    async fn open_bi_inner(&self) -> Result<(Self::Send, Self::Recv)> {
        Ok((
            WsSend::new(self.tx.clone()),
            WsRecv::new(self.in_rx.clone()),
        ))
    }

    async fn open_uni_inner(&self) -> Result<Self::Send> {
        Ok(WsSend::new(self.tx.clone()))
    }

    /// На WS-соединении «принятый» поток неотличим от открытого: соединение
    /// уже установлено, данные идут в общий поток. Симметрия с QUIC
    /// сохраняется только сигнатурой.
    async fn accept_bi_inner(&self) -> Result<(Self::Send, Self::Recv)> {
        self.open_bi_inner().await
    }

    async fn accept_uni_inner(&self) -> Result<Self::Recv> {
        Ok(WsRecv::new(self.in_rx.clone()))
    }

    async fn close(&self, reset_code: u32, _reason: &str) -> Result<()> {
        self.tx
            .send(WsMsg::Close { code: reset_code })
            .await
            .map_err(|_| Error::ConnectionLost("ws engine + drop tx".into()))
    }
}
