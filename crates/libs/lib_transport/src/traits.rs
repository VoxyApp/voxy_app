use crate::stream::{
    Kind, Prefix, Stream, StreamKind, StreamReader, StreamWriter, reset_code, utils,
};
use crate::{Error, Result};
use bytes::{Bytes, BytesMut};
use lib_protocol::identifiers::StreamId;
use lib_utils::runtime::AsyncReadExt;

#[cfg(not(target_arch = "wasm32"))]
pub trait MaybeSend: Send {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send> MaybeSend for T {}

#[cfg(target_arch = "wasm32")]
pub trait MaybeSend {}
#[cfg(target_arch = "wasm32")]
impl<T> MaybeSend for T {}

// Аналогично для MaybeSync
#[cfg(not(target_arch = "wasm32"))]
pub trait MaybeSync: Sync {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Sync> MaybeSync for T {}

#[cfg(target_arch = "wasm32")]
pub trait MaybeSync {}
#[cfg(target_arch = "wasm32")]
impl<T> MaybeSync for T {}

/// Send-половина стрима.
#[allow(async_fn_in_trait)]
pub trait StreamSend: MaybeSend {
    fn write_all(&mut self, data: &[u8]) -> impl Future<Output = Result<()>> + MaybeSend;
    fn flush(&mut self) -> impl Future<Output = Result<()>> + MaybeSend;
    fn reset(&mut self, code: u32) -> Result<()>;
}

/// Recv-половина стрима.
#[allow(async_fn_in_trait)]
pub trait StreamRecv: MaybeSend {
    fn read_buf(&mut self, buf: &mut BytesMut) -> impl Future<Output = Result<usize>> + MaybeSend;
    async fn read_exact(&mut self, dst: &mut [u8]) -> Result<()>;
    fn stop(&mut self, code: u32) -> Result<()>;
}

/// Unreliable, unordered, connection-scoped delivery.
///
/// Независимый от `StreamTransport` capability: WS датаграмм не имеет и этот
/// трейт не реализует. QUIC/WebTransport реализует оба — generic-код
/// ограничивает себя нужным трейтом, компилятор не пускает датаграммную логику
/// на WS-путь.
#[allow(async_fn_in_trait)]
pub trait DatagramTransport: MaybeSend + MaybeSync + 'static {
    fn send_datagram_inner(&self, data: Bytes) -> impl Future<Output = Result<()>> + MaybeSend;
    fn receive_datagram_inner(&self) -> impl Future<Output = Result<Bytes>> + MaybeSend;
}

/// Reliable, ordered streams.
///
/// Слои:
/// - `*_inner` — реализует конкретный бэкенд: сырые open/accept без протокола.
/// - `*_raw` — default поверх inner: пишет/читает wire-префикс.
/// - typed — default поверх raw: валидация kind, сборка
///   `StreamReader`/`StreamWriter`.
#[allow(async_fn_in_trait)]
pub trait StreamTransport: MaybeSend + MaybeSync + 'static {
    type Send: StreamSend;
    type Recv: StreamRecv;

    // ========================================================================
    // INNER — реализует бэкенд. Сырые половины, без префикса.
    // ========================================================================

    async fn open_bi_inner(&self) -> Result<(Self::Send, Self::Recv)>;
    async fn open_uni_inner(&self) -> Result<Self::Send>;
    async fn accept_bi_inner(&self) -> Result<(Self::Send, Self::Recv)>;
    async fn accept_uni_inner(&self) -> Result<Self::Recv>;

    /// Принудительно закрыть соединение (connection-level close).
    async fn close(&self, reset_code: u32, reason: &str) -> Result<()>;

    // ========================================================================
    // RAW — default поверх inner. Префикс пишется/читается здесь, один раз.
    // ========================================================================

    /// Open a bi-directional stream with a runtime `kind`.
    async fn open_bi_raw(
        &self,
        kind: Kind,
        stream_id: StreamId,
    ) -> Result<(Self::Send, Self::Recv)> {
        let (mut send, recv) = self.open_bi_inner().await?;

        utils::write_prefix(&mut send, Prefix::new(kind, stream_id)).await?;

        Ok((send, recv))
    }

    /// Open a uni-directional stream with a runtime `kind`.
    async fn open_uni_raw(&self, kind: Kind, stream_id: StreamId) -> Result<Self::Send> {
        let mut send = self.open_uni_inner().await?;

        utils::write_prefix(&mut send, Prefix::new(kind, stream_id)).await?;

        Ok(send)
    }

    /// Accept a peer-initiated bi-directional stream and read its prefix.
    ///
    /// **No kind validation.** Caller must match on `prefix.kind` and dispatch
    /// to the appropriate `from_bi_parts::<K>` (or reject with `send.reset`).
    async fn accept_bi_raw(&self) -> Result<(Prefix, Self::Send, Self::Recv)> {
        let (send, mut recv) = self.accept_bi_inner().await?;

        let prefix = utils::read_prefix(&mut recv).await?;

        tracing::debug!("Accepted bi stream {:?} kind={}", prefix.id, prefix.kind);

        Ok((prefix, send, recv))
    }

    /// Accept a peer-initiated uni-directional stream and read its prefix.
    ///
    /// **No kind validation.** Caller must match on `prefix.kind` and dispatch
    /// to `from_uni_recv::<K>` (or reject with `recv.stop`).
    async fn accept_uni_raw(&self) -> Result<(Prefix, Self::Recv)> {
        let mut recv = self.accept_uni_inner().await?;

        let prefix = utils::read_prefix(&mut recv).await?;

        tracing::debug!("Accepted uni stream {:?} kind={}", prefix.id, prefix.kind);

        Ok((prefix, recv))
    }

    // ========================================================================
    // TYPED — default поверх raw. Код из старого `QuicStream`, 1 в 1.
    // ========================================================================

    /// Open a bi-directional stream and wrap into typed reader/writer.
    async fn open_bi<K: StreamKind>(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<(StreamReader<K, Self::Recv>, StreamWriter<K, Self::Send>)> {
        let (send, recv) = self.open_bi_raw(K::KIND, stream_id).await?;

        Ok(Stream::from_bi_parts::<K, Self::Send, Self::Recv>(
            send, recv, stream_id, auto_flush,
        ))
    }

    /// Open a uni-directional stream and wrap into typed writer.
    async fn open_uni<K: StreamKind>(
        &self,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<StreamWriter<K, Self::Send>> {
        let send = self.open_uni_raw(K::KIND, stream_id).await?;

        Ok(StreamWriter::new(stream_id, send, auto_flush))
    }

    /// Accept a bi-directional stream and validate `prefix.kind == K::KIND`.
    async fn accept_bi<K: StreamKind>(
        &self,
        auto_flush: bool,
    ) -> Result<(
        Prefix,
        StreamReader<K, Self::Recv>,
        StreamWriter<K, Self::Send>,
    )> {
        let (prefix, mut send, recv) = self.accept_bi_raw().await?;

        if prefix.kind != K::KIND {
            let _ = send.reset(reset_code::REQUEST_CANCELLED);
            return Err(Error::UnexpectedStreamKind {
                expected: K::KIND,
                got: prefix.kind,
            });
        }

        Ok((
            prefix,
            StreamReader::new(prefix.id, recv),
            StreamWriter::new(prefix.id, send, auto_flush),
        ))
    }

    /// Accept a uni-directional stream and validate `prefix.kind == K::KIND`.
    async fn accept_uni<K: StreamKind>(&self) -> Result<(Prefix, StreamReader<K, Self::Recv>)> {
        let (prefix, mut recv) = self.accept_uni_raw().await?;

        if prefix.kind != K::KIND {
            let _ = recv.stop(reset_code::REQUEST_CANCELLED);
            return Err(Error::UnexpectedStreamKind {
                expected: K::KIND,
                got: prefix.kind,
            });
        }

        Ok((prefix, StreamReader::new(prefix.id, recv)))
    }

    fn remote_address(&self) -> Option<String> {
        None
    }
}
