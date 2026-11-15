//! # service_framework
//!
//! Runtime for connection-oriented services over QUIC. A service implements
//! [`ServiceRole`] (wire types, handshake, per-kind handler) and plugs into
//! [`Runtime`]. The framework owns everything else: handshake, connection
//! supervisor, control stream, orchestrator loop, typed channels.
//!
//! ## Data flow
//!
//! ```text
//! ClientHello  →  QuicServer  →  handle_connection::<S>
//!                                    │
//!                                    ▼
//!                              S::handshake  →  HandshakeOutcome
//!                                    │
//!                                    ▼
//!                              ServiceState::register
//!                                    │
//!                                    ▼
//!                              Connection<S>::run_loop
//!                                ├── spawn_control (CONTROL_KIND)
//!                                ├── open_streams (from OpenedStreams)
//!                                │     └── QuicStream::open_bi_raw
//!                                │           └── S::build_handler
//!                                └── supervisor: JoinSet + ConnCmdRx
//!                                      │
//!                                      ▼
//!                              OrchestratorCommand<S>
//!                                      │
//!                                      ▼
//!                              L::on_*  →  Vec<Action<S>>
//!                                      │
//!                                      ▼
//!                              execute(action) → ConnCmdTx<S>
//! ```
//!
//! ## Adding a service
//!
//! 1. Declare `Kind` constants (typically via `QuicStreamKind`).
//! 2. Implement [`ServiceRole`] for your service type.
//! 3. Implement [`OrchestratorLogic<S>`] for your business logic.
//! 4. Call [`Runtime::<S, L>::serve`] (or `spawn` for manual server setup)
//!    in `main`.
//! 5. Pass [`InnerState<S>`] to `QuicServer::run(handle_connection::<S>, ...)`
//!    if you use `spawn` instead of `serve`.
//!
//! See `service_voice` for a complete example.

pub mod state;
pub mod stream;

#[cfg(any(test, feature = "testing"))]
pub mod testing;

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

pub use action::{Action, DispatchTarget};
pub use channel::{
    ConnCmdRx, ConnCmdTx, OrchCmdRx, OrchCmdTx, StreamEventRx, StreamEventTx, conn_channel,
    orchestrator_channel, stream_channel,
};
pub use client::OrchestratorClient;
pub use command::{
    ConnectionCommand, DisconnectReason, OrchestratorCommand, RegisterOutcome, StreamFinished,
};
pub use connection::{Connection, ConnectionCore, ControlParts};
pub use error::{Error, Result};
pub use event::{InboundMessage, OutboundMessage, StreamEvent};
pub use guards::ConnGuard;
pub use handshake::{InnerState, handle_connection};
pub use orchestrator::OrchestratorLogic;
pub use role::{AuthContext, HandshakeOutcome, ServiceRole, StreamBudget, StreamContext};
pub use runtime::{RunningService, Runtime};
pub use service::{ConnectionHandle, Service, ServiceHandle, ServiceState, ServiceStats};
pub use state::{BaseConnectionState, ConnectionPhase, ConnectionState};
