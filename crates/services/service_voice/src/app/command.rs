use lib_protocol::{ResumeHash, ResumeSecret, identifiers::ConnectionId, state::StateReader};
use lib_services::stream_type::StreamType;
use tokio::sync::oneshot;

use crate::Error;
use crate::app::{
    channel::ConnCmdTxAsync,
    event::{InboundMessage, StreamEvent},
    ids::StreamBudget,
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
        stream_id: lib_protocol::identifiers::StreamId,
        ty: StreamType,
    },
    StreamClosed {
        conn: ConnectionId,
        stream_id: lib_protocol::identifiers::StreamId,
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
        stream_id: lib_protocol::identifiers::StreamId,
        event: StreamEvent,
    },
    Shutdown,

    // internal, produced by `Connection::receive`
    StreamFinished(StreamFinished),
    WorkerPanic(tokio::task::JoinError),
}

pub struct StreamFinished {
    pub stream_id: lib_protocol::identifiers::StreamId,
    pub ty: StreamType,
}
