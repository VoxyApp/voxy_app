use bytes::Bytes;
use core::time::Duration;
use tokio::time::interval;
use wtx::collections::Vector;
use wtx::net::Stream;
use wtx::tls::TlsCtx;
use wtx::web_socket::{
    Frame, OpCode, WebSocket, WebSocketPayloadOrigin,
    web_socket_compression::NegotiatedWsCompression,
};

use super::{WS_CHUNK_SIZE, WS_PING_INTERVAL, WsInTx, WsMsg, WsOutRx};

pub(crate) async fn run_ws<NC, S, TCX, const IS_CLIENT: bool>(
    mut ws: WebSocket<NC, S, TCX, IS_CLIENT>,
    mut out_rx: WsOutRx,
    in_tx: WsInTx,
) where
    NC: NegotiatedWsCompression,
    S: Stream,
    TCX: TlsCtx,
{
    let mut scratch = Vector::new();
    let mut ping = interval(WS_PING_INTERVAL);
    ping.tick().await; // поглощаем немедленный первый тик

    'engine: loop {
        while let Ok(msg) = out_rx.try_recv() {
            if !handle_out(&mut ws, msg).await {
                break 'engine;
            }
        }

        tokio::select! {
            msg = out_rx.recv() => {
                match msg {
                    Ok(msg) => {
                        if !handle_out(&mut ws, msg).await {
                            break 'engine;
                        }
                    }
                    // Все отправители дропнуты: соединение больше не нужно.
                    Err(_) => break 'engine,
                }
            }
            _ = ping.tick() => {
                let payload = Vector::new();
                if let Ok(mut frame) = Frame::new_fin(OpCode::Ping, payload) {
                    if ws.write_frame(&mut frame).await.is_err() {
                        break 'engine;
                    }
                }
            }
            frame = ws.read_frame(&mut scratch, WebSocketPayloadOrigin::Adaptive) => {
                match frame {
                    Ok(frame) => match frame.op_code() {
                        OpCode::Close => break 'engine,
                        OpCode::Ping | OpCode::Pong => {}
                        OpCode::Binary | OpCode::Text => {
                            let payload = Bytes::copy_from_slice(frame.payload());
                            // Fire-and-forget: при полной очереди кадр
                            // дропается — движок не должен блокироваться
                            // на медленном читателе.
                            let _ = in_tx.try_send(payload);
                        }
                        _ => {}
                    },
                    Err(_) => break 'engine,
                }
            }
        }
    }
}

/// Обработка исходящего сообщения. Возвращает false при закрытии соединения.
async fn handle_out<NC, S, TCX, const IS_CLIENT: bool>(
    ws: &mut WebSocket<NC, S, TCX, IS_CLIENT>,
    msg: WsMsg,
) -> bool
where
    NC: NegotiatedWsCompression,
    S: Stream,
    TCX: TlsCtx,
{
    match msg {
        WsMsg::Data { mut data } => {
            while !data.is_empty() {
                let chunk = data.split_to(data.len().min(WS_CHUNK_SIZE));
                let mut payload = Vector::new();
                payload.extend_from_copyable_slice(&chunk);
                let Ok(mut frame) = Frame::new_fin(OpCode::Binary, payload) else {
                    return false;
                };
                if ws.write_frame(&mut frame).await.is_err() {
                    return false;
                }
            }
            true
        }
        WsMsg::Close { code } => {
            // Payload Close: первые два байта — код big-endian, дальше reason.
            let payload = [(code >> 8) as u8, code as u8];
            if let Ok(mut frame) = Frame::new_fin(OpCode::Close, payload) {
                let _ = ws.write_frame(&mut frame).await;
            }
            false
        }
        WsMsg::Flush { ack } => {
            // К этому моменту всё, что было отправлено до Flush, уже записано:
            // FIFO канала + последовательная запись в handle_out.
            let _ = ack.send(Ok(()));
            true
        }
    }
}
