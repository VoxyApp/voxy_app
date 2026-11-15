//! Connection state shared across every service.
//!
//! Every service's `State` carries at least the fields in
//! [`BaseConnectionState`] — who the peer is, what permissions they have,
//! what phase the connection is in. Services with extra per-connection data
//! wrap `BaseConnectionState` in their own struct and implement
//! [`ConnectionState`]. Services that only need the base fields use
//! `BaseConnectionState` directly — it implements the trait itself.

use std::net::SocketAddr;
use std::time::Instant;

use lib_protocol::PermMask;
use lib_protocol::identifiers::{ConnectionId, UserId};

/// Fields every connection has, regardless of service.
#[derive(Debug, Clone)]
pub struct BaseConnectionState {
    pub id: ConnectionId,
    pub user_id: UserId,
    pub addr: SocketAddr,
    pub perm_mask: PermMask,
    pub connected_at: Instant,
    pub phase: ConnectionPhase,
}

/// Lifecycle phase of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionPhase {
    Handshaking,
    Active,
    Closing,
}

/// What every `ServiceRole::State` must implement.
///
/// `BaseConnectionState` implements this trivially — services that don't
/// need extra per-connection fields should use it directly as their `State`.
/// Services that do wrap it in their own struct.
pub trait ConnectionState: Clone + Send + Sync + 'static {
    fn base(&self) -> &BaseConnectionState;
    fn base_mut(&mut self) -> &mut BaseConnectionState;
}

impl ConnectionState for BaseConnectionState {
    fn base(&self) -> &BaseConnectionState {
        self
    }
    fn base_mut(&mut self) -> &mut BaseConnectionState {
        self
    }
}
