use lib_protocol::PermMask;
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_quic::stream::Kind;

use crate::command::DisconnectReason;
use crate::role::ServiceRole;

#[derive(Debug, Clone, Copy)]
pub enum DispatchTarget {
    One(ConnectionId),
    All,
}

pub enum Action<S: ServiceRole> {
    SendControl {
        target: DispatchTarget,
        event: S::ControlOut,
    },
    SendStream {
        conn: ConnectionId,
        stream_id: StreamId,
        event: S::StreamEvent,
    },
    OpenStream {
        conn: ConnectionId,
        kind: Kind,
        stream_id: StreamId,
    },
    CloseStream {
        conn: ConnectionId,
        stream_id: StreamId,
    },
    Kick {
        conn: ConnectionId,
        reason: DisconnectReason,
    },
    UpdateAuth {
        conn: ConnectionId,
        perm_mask: PermMask,
    },
}
