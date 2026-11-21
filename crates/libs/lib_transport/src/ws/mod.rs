//! WS-бэкенд lib_transport поверх wtx.
//!
//! Архитектура: non-split `WebSocket` живёт целиком в одном движке.
//! В этом режиме `read_frame` сам отвечает на Ping/Pong и Close, поэтому
//! `WebSocketBridge` не нужен вовсе. `WsSend` и `WsRecv` — концы каналов,
//! ни одного типа wtx внутри.
//!
//! У WS нет стримов: `open_bi`/`open_uni` возвращают хендлы на единственный
//! дуплексный поток соединения. Несколько recv'ов делят один входящий
//! поток (broadcast); разделение по смыслу — зона протокола поверх.

pub mod client;
#[cfg(feature = "server")]
pub mod server;

pub use client::WsClient;
#[cfg(feature = "server")]
pub use server::WsServer;

pub use recv::WsRecv;
pub use send::WsSend;
pub use transport::WsTransport;

mod engine;
mod recv;
mod send;
mod transport;

use lib_crypto::random::TryRandom;
use lib_crypto::secret::Secret32;

use core::future::Future;
use std::time::Duration;

use bytes::Bytes;
use wtx::net::Stream;
use wtx::tls::TlsCtx;
use wtx::web_socket::{WebSocket, web_socket_compression::NegotiatedWsCompression};

/// Очередь к движку: MPSC (много отправителей — клоны `WsSend`, один
/// консьюмер — движок), async-половина crossfire.
pub(crate) type WsOutTx = crossfire::MAsyncTx<crossfire::mpsc::Array<WsMsg>>;
pub(crate) type WsOutRx = crossfire::AsyncRx<crossfire::mpsc::Array<WsMsg>>;

/// Очередь от движка к читателям: MPMC, async-половина crossfire.
pub type WsInTx = crossfire::MAsyncTx<crossfire::mpmc::Array<Bytes>>;
pub type WsInRx = crossfire::MAsyncRx<crossfire::mpmc::Array<Bytes>>;

use crate::Result;

/// Интервал keepalive-ping (аналог keep_alive_interval у QUIC).
pub(crate) const WS_PING_INTERVAL: Duration = Duration::from_secs(30);

/// Размер одного бинарного кадра на проводе.
pub(crate) const WS_CHUNK_SIZE: usize = 64 * 1024;

/// Ёмкость очереди к движку: backpressure + запас для sync-`reset`.
pub(crate) const WS_OUT_CHANNEL_CAP: usize = 64;

/// Ёмкость broadcast-очереди от движка к recv'ам (backpressure на чтение).
pub(crate) const WS_IN_CHANNEL_CAP: usize = 64;

/// Минимальный reserve при чтении, если capacity `BytesMut` исчерпана.
pub(crate) const WS_RECV_RESERVE: usize = 8 * 1024;

/// Сообщение движку соединения.
pub(crate) enum WsMsg {
    /// Данные протокола; движок сам нарежет на кадры.
    Data { data: Bytes },
    /// Close-кадр с кодом закрытия.
    Close { code: u32 },
    /// Подтверждение записи всех предыдущих данных в сокет.
    Flush {
        ack: crossfire::oneshot::TxOneshot<Result<()>>,
    },
}

/// Разбирает установленный WS-коннект на транспорт и будущее движка.
///
/// Движок НЕ спавнится здесь: future'ы методов `wtx::Stream` не
/// декларируют Send, поэтому generic-спавн не доказуем. Спавнить
/// (или дрейвить через `join!`) надо вызывающей стороне, где `S` и
/// `TCX` уже конкретные типы. `'static` обязателен: opaque-future
/// захватывает дженерики.
pub(crate) fn create_ws<NC, S, TCX, const IS_CLIENT: bool>(
    ws: WebSocket<NC, S, TCX, IS_CLIENT>,
) -> (WsTransport, impl Future<Output = ()> + 'static)
where
    NC: NegotiatedWsCompression + 'static,
    S: Stream + 'static,
    TCX: TlsCtx + 'static,
{
    let (out_tx, out_rx): (WsOutTx, WsOutRx) =
        crossfire::mpsc::bounded_async::<WsMsg>(WS_OUT_CHANNEL_CAP);
    let (in_tx, in_rx): (WsInTx, WsInRx) =
        crossfire::mpmc::bounded_async::<Bytes>(WS_IN_CHANNEL_CAP);
    let engine = engine::run_ws(ws, out_rx, in_tx);
    (WsTransport::new(out_tx, in_rx), engine)
}
