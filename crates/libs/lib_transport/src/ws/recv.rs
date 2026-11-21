use bytes::{BufMut, Bytes, BytesMut};

use crate::ws::WsInRx;
use crate::{Error, Result, StreamRecv};

use super::WS_RECV_RESERVE;

/// Recv-половина WS-соединения: читатель входящего потока.
///
/// Входящие кадры раздаются через mpmc: каждый кадр забирает ровно один
/// recv. Разделение сообщений между стримами — зона протокола поверх.
pub struct WsRecv {
    rx: WsInRx,
    /// Остаток недочитанного сообщения.
    pending: Option<Bytes>,
    /// Установлен после `stop` или закрытия движка: дальше только EOF.
    closed: bool,
}

impl WsRecv {
    pub(crate) fn new(rx: WsInRx) -> Self {
        Self {
            rx,
            pending: None,
            closed: false,
        }
    }
}

impl StreamRecv for WsRecv {
    async fn read_buf(&mut self, dst: &mut BytesMut) -> Result<usize> {
        // 1. Явно закрыт — EOF.
        if self.closed {
            return Ok(0);
        }

        // 2. Остаток прошлого сообщения — без похода в канал.
        if let Some(p) = self.pending.as_mut() {
            if dst.capacity() == dst.len() {
                dst.reserve(WS_RECV_RESERVE);
            }
            let free = dst.capacity() - dst.len();
            let n = p.len().min(free);
            dst.put_slice(&p[..n]);
            *p = p.slice(n..);
            if p.is_empty() {
                self.pending = None;
            }
            return Ok(n);
        }

        // 3. Новая порция от движка.
        loop {
            match self.rx.recv().await {
                Ok(data) if data.is_empty() => {
                    // Пустой кадр — легитимная вещь на WS (например, открывающий
                    // фрейм стрима), а не конец потока. Пропускаем и ждём дальше.
                    continue;
                }
                Ok(data) => {
                    if dst.capacity() == dst.len() {
                        dst.reserve(WS_RECV_RESERVE);
                    }
                    let free = dst.capacity() - dst.len();
                    let n = data.len().min(free);
                    dst.put_slice(&data[..n]);
                    if n < data.len() {
                        self.pending = Some(data.slice(n..));
                    }
                    return Ok(n);
                }
                // Все продюсеры (движок) дропнуты — соединение закрыто, EOF.
                Err(_) => {
                    self.closed = true;
                    return Ok(0);
                }
            }
        }
    }

    /// Ровно `dst.len()` байт или `Error::Eof`, если пир закрыл стрим раньше.
    async fn read_exact(&mut self, dst: &mut [u8]) -> Result<()> {
        let mut filled = 0;
        while filled < dst.len() {
            let mut chunk = BytesMut::with_capacity(dst.len() - filled);
            match self.read_buf(&mut chunk).await? {
                0 => return Err(Error::Eof),
                n => {
                    dst[filled..filled + n].copy_from_slice(&chunk[..n]);
                    filled += n;
                }
            }
        }
        Ok(())
    }

    /// Локальное закрытие чтения: дальше `read_buf` отдаёт EOF.
    fn stop(&mut self, _code: u32) -> Result<()> {
        self.closed = true;
        self.pending = None;
        Ok(())
    }
}
