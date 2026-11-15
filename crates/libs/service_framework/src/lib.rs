mod action;
mod channel;
mod client;
mod command;
mod connection;
mod error;
mod event;
mod guards;
mod handshake;
mod orchestrator;
mod role;
mod runtime;
mod service;

pub mod stream;

pub use action::{Action, DispatchTarget};
pub use channel::{
    ConnCmdRx, ConnCmdTx, OrchCmdRx, OrchCmdTx, StreamEventRx, StreamEventTx, conn_channel,
    orchestrator_channel, stream_channel,
};
pub use client::OrchestratorClient;
pub use command::{
    ConnectionCommand, DisconnectReason, OrchestratorCommand, RegisterOutcome, StreamFinished,
};
pub use connection::{Connection, ControlParts};
pub use error::{Error, Result};
pub use event::{InboundMessage, OutboundMessage, StreamEvent};
pub use guards::ConnGuard;
pub use handshake::{InnerState, handle_connection};
pub use orchestrator::OrchestratorLogic;
pub use role::{AuthContext, HandshakeOutcome, ServiceRole, StreamBudget, StreamContext};
pub use runtime::Runtime;
pub use service::{ConnectionHandle, Service, ServiceHandle, ServiceState};
