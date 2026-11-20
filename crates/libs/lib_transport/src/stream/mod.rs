//! Transport stream primitives.
//!
//! `Stream` is a non-generic namespace. The stream kind `K` is chosen
//! per-call, so callers can:
//!
//! - **open** a stream of known kind: `Stream::open_bi::<K>(...)`
//! - **open** a stream with a runtime kind: `Stream::open_bi_raw(...)`
//! - **accept** a stream of known kind: `Stream::accept_bi::<K>(...)`
//! - **accept any** and dispatch by kind: `accept_bi_raw` → match on
//!   `prefix.kind` → `from_bi_parts::<K>`
//!
//! Two stream modes are supported:
//!
//! - **Bi-directional** (`bi`): both sides read and write.
//! - **Uni-directional** (`uni`): opener writes, acceptor reads only.
//!
//! `accept_bi::<K>` / `accept_uni::<K>` validate `prefix.kind == K::KIND` and
//! tear the stream down on mismatch — `RESET_STREAM` on bi (send half),
//! `STOP_SENDING` on uni (recv half). `accept_bi_raw` / `accept_uni_raw` do
//! **not** validate: caller is expected to match on `prefix.kind` and reject
//! explicitly.
//!
//! Логика (префикс, валидация kind, сборка reader/writer) живёт в дефолтах
//! `traits::Transport` — здесь только фасад со старыми именами.

pub mod opened;
pub mod reset_code;
pub mod utils;

mod kind;
mod prefix;
mod reader;
mod topology;
mod writer;

#[cfg(test)]
mod tests;

pub use kind::{Kind, StreamKind};
pub use prefix::Prefix;
pub use reader::{ReadState, StreamReader};
pub use topology::{MasterAlreadySet, StreamGroup, TopologyEffect};
pub use writer::StreamWriter;

/// Length-prefix header size in bytes (`u32 BE`).
pub(crate) const HEADER_SIZE: usize = 4;

use lib_protocol::identifiers::StreamId;

use crate::{StreamRecv, StreamSend, StreamTransport};

use super::Result;

/// Non-generic namespace for stream open/accept primitives.
///
/// The stream kind `K: StreamKind` is supplied per method, not per type.
/// This lets the same `Stream` accept any incoming stream and dispatch
/// by `prefix.kind` at runtime.
pub struct Stream;

impl Stream {
    // ========================================================================
    // Raw accept — for dynamic dispatch
    // ========================================================================

    /// Accept a peer-initiated bi-directional stream and read its prefix.
    ///
    /// **No kind validation.** Caller must match on `prefix.kind` and dispatch
    /// to the appropriate `from_bi_parts::<K>` (or reject with `send.reset`).
    pub async fn accept_bi_raw<T: StreamTransport>(
        session: &T,
    ) -> Result<(Prefix, T::Send, T::Recv)> {
        session.accept_bi_raw().await
    }

    /// Accept a peer-initiated uni-directional stream and read its prefix.
    ///
    /// **No kind validation.** Caller must match on `prefix.kind` and dispatch
    /// to `from_uni_recv::<K>` (or reject with `recv.stop`).
    pub async fn accept_uni_raw<T: StreamTransport>(session: &T) -> Result<(Prefix, T::Recv)> {
        session.accept_uni_raw().await
    }

    // ========================================================================
    // Typed accept — when the kind is already known
    // ========================================================================

    /// Accept a bi-directional stream and validate `prefix.kind == K::KIND`.
    pub async fn accept_bi<T: StreamTransport, K: StreamKind>(
        session: &T,
        auto_flush: bool,
    ) -> Result<(Prefix, StreamReader<K, T::Recv>, StreamWriter<K, T::Send>)> {
        session.accept_bi::<K>(auto_flush).await
    }

    /// Accept a uni-directional stream and validate `prefix.kind == K::KIND`.
    pub async fn accept_uni<T: StreamTransport, K: StreamKind>(
        session: &T,
    ) -> Result<(Prefix, StreamReader<K, T::Recv>)> {
        session.accept_uni::<K>().await
    }

    // ========================================================================
    // Raw open — for runtime kind
    // ========================================================================

    /// Open a bi-directional stream with a runtime `kind`.
    ///
    /// The wire prefix is written here, once. `open_bi::<K>` delegates to
    /// this function — the transport-level prefix encoding lives in a single
    /// place.
    pub async fn open_bi_raw<T: StreamTransport>(
        session: &T,
        kind: Kind,
        stream_id: StreamId,
    ) -> Result<(T::Send, T::Recv)> {
        session.open_bi_raw(kind, stream_id).await
    }

    /// Open a uni-directional stream with a runtime `kind`.
    pub async fn open_uni_raw<T: StreamTransport>(
        session: &T,
        kind: Kind,
        stream_id: StreamId,
    ) -> Result<T::Send> {
        session.open_uni_raw(kind, stream_id).await
    }

    // ========================================================================
    // Typed open — thin wrappers over `*_raw`
    // ========================================================================

    pub async fn open_bi<T: StreamTransport, K: StreamKind>(
        session: &T,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<(StreamReader<K, T::Recv>, StreamWriter<K, T::Send>)> {
        session.open_bi::<K>(stream_id, auto_flush).await
    }

    pub async fn open_uni<T: StreamTransport, K: StreamKind>(
        session: &T,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<StreamWriter<K, T::Send>> {
        session.open_uni::<K>(stream_id, auto_flush).await
    }

    // ========================================================================
    // Build typed from raw halves
    // ========================================================================

    pub fn from_bi_parts<K: StreamKind, S: StreamSend, R: StreamRecv>(
        send: S,
        recv: R,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> (StreamReader<K, R>, StreamWriter<K, S>) {
        (
            StreamReader::new(stream_id, recv),
            StreamWriter::new(stream_id, send, auto_flush),
        )
    }

    pub fn from_uni_recv<K: StreamKind, R: StreamRecv>(
        recv: R,
        stream_id: StreamId,
    ) -> StreamReader<K, R> {
        StreamReader::new(stream_id, recv)
    }
}
