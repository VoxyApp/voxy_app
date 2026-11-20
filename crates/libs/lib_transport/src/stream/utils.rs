// ============================================================================
// Kind validation
// ============================================================================

use super::{Prefix, StreamKind};
use crate::traits::{StreamRecv, StreamSend};
use crate::{Error, Result};

/// Reject `prefix` if `prefix.kind != K::KIND`. No side effects.
pub fn check_kind<K: StreamKind>(prefix: &Prefix) -> Result<()> {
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
pub async fn read_prefix<R: StreamRecv>(recv: &mut R) -> Result<Prefix> {
    let mut buf = [0u8; Prefix::SIZE];
    recv.read_exact(&mut buf).await?;
    Prefix::decode(&buf)
}

/// Encode and write the prefix, then flush. Prefix is part of stream setup —
/// it must reach the peer before any message, so `flush` is unconditional.
pub async fn write_prefix<S: StreamSend>(send: &mut S, prefix: Prefix) -> Result<()> {
    send.write_all(&prefix.encode()).await?;
    send.flush().await?;
    Ok(())
}
