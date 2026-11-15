use std::net::SocketAddr;
use std::time::Instant;

use lib_protocol::{
    PermMask,
    identifiers::{ConnectionId, UserId},
};

/// Per-connection shared state. Written only by `Connection`, read from every
/// stream handler and by `Service`.
#[derive(Debug, Clone)]
pub struct ConnectionState {
    pub id: ConnectionId,
    pub user_id: UserId,
    pub addr: SocketAddr,
    pub perm_mask: PermMask,
    pub connected_at: Instant,
    pub phase: ConnectionPhase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionPhase {
    Handshaking,
    Active,
    Closing,
}
