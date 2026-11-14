// ============================================================================
// Kind validation
// ============================================================================

use super::{Error, Result};
use crate::stream::{PREFIX_SIZE, Prefix, QuicStreamKind};
use crate::{runtime::*, stream::RESET_CODE_KIND_MISMATCH};
use lib_protocol::identifiers::StreamId;
use webtrans::{RecvStream, SendStream, Session};

/// Reject `prefix` if `prefix.kind != K::KIND`. No side effects.
pub fn check_kind<K: QuicStreamKind>(prefix: &Prefix) -> Result<()> {
    if prefix.kind != K::KIND {
        return Err(Error::UnexpectedStreamKind {
            expected: K::KIND,
            got: prefix.kind,
        });
    }
    Ok(())
}

// ============================================================================
// Wire prefix helpers
// ============================================================================
//
// `read_prefix` and `write_prefix` are the only places that touch the prefix
// on the wire. Both `accept_{bi,uni}` and `open_{bi,uni}` route through them.

/// Read `PREFIX_SIZE` bytes and decode. Does not validate `kind`.
pub async fn read_prefix(recv: &mut RecvStream) -> Result<Prefix> {
    let mut buf = [0u8; PREFIX_SIZE];
    recv.read_exact(&mut buf)
        .await
        .map_err(|e| Error::StreamReadFailed(e.to_string()))?;
    Prefix::decode(&buf)
}

/// Encode and write the prefix, then flush. Prefix is part of stream setup —
/// it must reach the peer before any message, so `flush` is unconditional.
pub async fn write_prefix(send: &mut SendStream, prefix: Prefix) -> Result<()> {
    send.write_all(&prefix.encode())
        .await
        .map_err(|e| Error::StreamWriteFailed(e.to_string()))?;
    send.flush().await?;
    Ok(())
}
