//! QUIC stream primitives.
//!
//! `QuicStream` is a non-generic namespace. The stream kind `K` is chosen
//! per-call, so callers can:
//!
//! - **open** a stream of known kind: `QuicStream::open_bi::<K>(...)`
//! - **accept** a stream of known kind: `QuicStream::accept_bi::<K>(...)`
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
//! Concrete `Kind` impls live in [`builtin`] — temporary location, will move
//! to `lib_services::gateway` once wire-types stabilise there.

mod kind;
mod prefix;
mod reader;
mod utils;
mod writer;

#[cfg(test)]
mod tests;

pub use kind::{KIND_SIZE, QuicStreamKind};
pub use prefix::{Kind, PREFIX_SIZE, Prefix};
pub use reader::{QuicStreamReader, ReadState};
pub use writer::QuicStreamWriter;

/// Length-prefix header size in bytes (`u32 BE`).
pub(crate) const HEADER_SIZE: usize = 4;

/// Application error code sent to the peer when we reject a stream because
/// its wire `kind` does not match `K::KIND`.
///
/// Carrier depends on stream direction:
/// - `accept_bi`  → `RESET_STREAM` via `SendStream::reset`
/// - `accept_uni` → `STOP_SENDING` via `RecvStream::stop`
const RESET_CODE_KIND_MISMATCH: u32 = 8;

use crate::runtime::*;
use lib_protocol::identifiers::StreamId;
use webtrans::{RecvStream, SendStream, Session};

use super::{Error, Result};

/// Non-generic namespace for stream open/accept primitives.
///
/// The stream kind `K: QuicStreamKind` is supplied per method, not per type.
/// This lets the same `QuicStream` accept any incoming stream and dispatch
/// by `prefix.kind` at runtime.
pub struct QuicStream;

impl QuicStream {
    // ========================================================================
    // Raw accept — for dynamic dispatch
    // ========================================================================

    /// Accept a peer-initiated bi-directional stream and read its prefix.
    ///
    /// **No kind validation.** Caller must match on `prefix.kind` and dispatch
    /// to the appropriate `from_bi_parts::<K>` (or reject with `send.reset`).
    pub async fn accept_bi_raw(session: &Session) -> Result<(Prefix, SendStream, RecvStream)> {
        let (send, mut recv) = session
            .accept_bi()
            .await
            .map_err(|e| Error::ConnectionLost(e.to_string()))?;

        let prefix = utils::read_prefix(&mut recv).await?;

        tracing::debug!("Accepted bi stream {:?} kind={}", prefix.id, prefix.kind);

        Ok((prefix, send, recv))
    }

    /// Accept a peer-initiated uni-directional stream and read its prefix.
    ///
    /// **No kind validation.** Caller must match on `prefix.kind` and dispatch
    /// to `from_uni_recv::<K>` (or reject with `recv.stop`).
    pub async fn accept_uni_raw(session: &Session) -> Result<(Prefix, RecvStream)> {
        let mut recv = session
            .accept_uni()
            .await
            .map_err(|e| Error::ConnectionLost(e.to_string()))?;

        let prefix = utils::read_prefix(&mut recv).await?;

        tracing::debug!("Accepted uni stream {:?} kind={}", prefix.id, prefix.kind);

        Ok((prefix, recv))
    }

    // ========================================================================
    // Typed accept — when the kind is already known
    // ========================================================================

    /// Accept a bi-directional stream and validate `prefix.kind == K::KIND`.
    pub async fn accept_bi<K: QuicStreamKind>(
        session: &Session,
        auto_flush: bool,
    ) -> Result<(Prefix, QuicStreamReader<K>, QuicStreamWriter<K>)> {
        let (prefix, mut send, recv) = Self::accept_bi_raw(session).await?;

        if prefix.kind != K::KIND {
            let _ = send.reset(RESET_CODE_KIND_MISMATCH);
            return Err(Error::UnexpectedStreamKind {
                expected: K::KIND,
                got: prefix.kind,
            });
        }

        Ok((
            prefix,
            QuicStreamReader::new(prefix.id, recv),
            QuicStreamWriter::new(prefix.id, send, auto_flush),
        ))
    }

    /// Accept a uni-directional stream and validate `prefix.kind == K::KIND`.
    pub async fn accept_uni<K: QuicStreamKind>(
        session: &Session,
    ) -> Result<(Prefix, QuicStreamReader<K>)> {
        let (prefix, mut recv) = Self::accept_uni_raw(session).await?;

        if prefix.kind != K::KIND {
            let _ = recv.stop(RESET_CODE_KIND_MISMATCH);
            return Err(Error::UnexpectedStreamKind {
                expected: K::KIND,
                got: prefix.kind,
            });
        }

        Ok((prefix, QuicStreamReader::new(prefix.id, recv)))
    }

    // ========================================================================
    // Typed open
    // ========================================================================

    pub async fn open_bi<K: QuicStreamKind>(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<(QuicStreamReader<K>, QuicStreamWriter<K>)> {
        let (mut send, recv) = session
            .open_bi()
            .await
            .map_err(|e| Error::ConnectionLost(e.to_string()))?;

        utils::write_prefix(&mut send, Prefix::new(K::KIND, stream_id)).await?;

        Ok(Self::from_bi_parts::<K>(send, recv, stream_id, auto_flush))
    }

    pub async fn open_uni<K: QuicStreamKind>(
        session: &Session,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> Result<QuicStreamWriter<K>> {
        let mut send = session
            .open_uni()
            .await
            .map_err(|e| Error::ConnectionLost(e.to_string()))?;

        utils::write_prefix(&mut send, Prefix::new(K::KIND, stream_id)).await?;

        Ok(QuicStreamWriter::new(stream_id, send, auto_flush))
    }

    // ========================================================================
    // Build typed from raw halves
    // ========================================================================

    pub fn from_bi_parts<K: QuicStreamKind>(
        send: SendStream,
        recv: RecvStream,
        stream_id: StreamId,
        auto_flush: bool,
    ) -> (QuicStreamReader<K>, QuicStreamWriter<K>) {
        (
            QuicStreamReader::new(stream_id, recv),
            QuicStreamWriter::new(stream_id, send, auto_flush),
        )
    }

    pub fn from_uni_recv<K: QuicStreamKind>(
        recv: RecvStream,
        stream_id: StreamId,
    ) -> QuicStreamReader<K> {
        QuicStreamReader::new(stream_id, recv)
    }
}
