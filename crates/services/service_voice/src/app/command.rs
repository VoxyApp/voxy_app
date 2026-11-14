use std::net::SocketAddr;

use lib_protocol::{
    ResumeHash, ResumeSecret, StreamType,
    identifiers::{ConnectionId, UserId},
    state::StateReader,
};
use tokio::sync::oneshot;

use crate::Error;
use crate::app::{
    channel::ConnCmdTxAsync,
    event::{InboundMessage, StreamEvent},
    ids::{StreamBudget, StreamKey},
    state::ConnectionState,
};

// ============ Service input ============

pub enum ServiceCommand {
    Register {
        state: StateReader<ConnectionState>,
        budget: StreamBudget,
        resume_hash: Option<ResumeHash>,
        conn_tx: ConnCmdTxAsync,
        resp: oneshot::Sender<Result<RegisterOutcome, Error>>,
    },
    Unregister {
        conn: ConnectionId,
    },
    StreamOpened {
        conn: ConnectionId,
        key: StreamKey,
        ty: StreamType,
    },
    StreamClosed {
        conn: ConnectionId,
        key: StreamKey,
    },
    Inbound {
        conn: ConnectionId,
        msg: InboundMessage,
    },
    Shutdown,
}

#[derive(Debug)]
pub struct RegisterOutcome {
    pub resume_secret: ResumeSecret,
    pub resumed: bool,
}

// ============ Connection input ============

pub enum ConnectionCommand {
    Dispatch {
        key: StreamKey,
        event: StreamEvent,
    },
    Shutdown,

    // internal, produced by `Connection::receive`
    AcceptStream {
        ty: StreamType,
        send: lib_quic::SendStream,
        recv: lib_quic::RecvStream,
    },
    StreamFinished(StreamFinished),
    WorkerPanic(tokio::task::JoinError),
}

pub struct StreamFinished {
    pub key: StreamKey,
    pub ty: StreamType,
}
