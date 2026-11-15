use std::net::SocketAddr;

use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::StateReader;
use lib_protocol::PermMask;
use lib_protocol::ResumeHash;
use lib_quic::stream::Kind;
use tokio::sync::oneshot;

use crate::channel::ConnCmdTx;
use crate::error::Error;
use crate::event::{InboundMessage, StreamEvent};
use crate::role::{AuthContext, ServiceRole, StreamBudget};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisconnectReason {
    ClientClosed,
    Error,
    Kicked,
}

pub struct RegisterOutcome {
    pub resumed: bool,
}

pub enum OrchestratorCommand<S: ServiceRole> {
    Register {
        conn_id: ConnectionId,
        state: StateReader<S::State>,
        budget: StreamBudget,
        resume_hash: Option<ResumeHash>,
        conn_tx: ConnCmdTx<S>,
        control_stream_id: StreamId,
        resp: oneshot::Sender<Result<RegisterOutcome, Error>>,
    },
    PeerConnected {
        conn: ConnectionId,
        auth: AuthContext,
        addr: SocketAddr,
    },
    PeerDisconnected {
        conn: ConnectionId,
        reason: DisconnectReason,
    },
    StreamOpened {
        conn: ConnectionId,
        stream_id: StreamId,
        kind: Kind,
    },
    StreamClosed {
        conn: ConnectionId,
        stream_id: StreamId,
    },
    Inbound {
        conn: ConnectionId,
        stream_id: StreamId,
        msg: InboundMessage<S>,
    },
    Internal(S::InternalEvent),
    Shutdown,
}

pub enum ConnectionCommand<S: ServiceRole> {
    Dispatch {
        stream_id: StreamId,
        event: StreamEvent<S>,
    },
    OpenStream {
        kind: Kind,
        stream_id: StreamId,
    },
    CloseStream {
        stream_id: StreamId,
    },
    Kick {
        reason: DisconnectReason,
    },
    UpdateAuth {
        perm_mask: PermMask,
    },
    Shutdown,
    StreamFinished(StreamFinished),
    WorkerPanic(tokio::task::JoinError),
}

pub struct StreamFinished {
    pub stream_id: StreamId,
    pub kind: Kind,
}
