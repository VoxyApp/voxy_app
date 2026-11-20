//! Per-connection supervisor.
//!
//! `Connection` owns the session, the live stream handlers, and the command
//! channel from `ServiceState`. It reacts to:
//!
//! - `ConnectionCommand` from the orchestrator (dispatch, open, close, kick);
//! - `StreamFinished` when any handler task exits;
//! - client-initiated post-handshake streams (resets them).
//!
//! State manipulation lives in [`ConnectionCore`] (testable without a QUIC
//! session); `Connection` adds the session and control-stream parts and
//! intercepts only `OpenStream`.

mod core;
mod open;
mod slots;
mod supervisor;

use std::ops::{Deref, DerefMut};

use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::StateReader;
use lib_transport::quic::transport::QuicTransport;

use crate::role::ServiceRole;
use crate::stream::{ControlReader, ControlWriter};

pub use core::ConnectionCore;
pub use slots::{Slot, Slots};

/// Control stream halves handed over from the handshake, consumed in
/// `on_open` via `spawn_control`.
pub struct ControlParts {
    pub reader: ControlReader<QuicTransport>,
    pub writer: ControlWriter<QuicTransport>,
    pub stream_id: StreamId,
}

pub struct Connection<S: ServiceRole> {
    pub(crate) core: ConnectionCore<S>,
    pub(crate) transport: QuicTransport,
    pub(crate) control_parts: Option<ControlParts>,
}

impl<S: ServiceRole> Connection<S> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: ConnectionId,
        transport: QuicTransport,
        orchestrator: crate::client::OrchestratorClient<S>,
        cmd_rx: crate::channel::ConnCmdRx<S>,
        budget: crate::role::StreamBudget,
        state: lib_protocol::state::StateWriter<S::State>,
        opened_streams: lib_transport::stream::opened::OpenedStreams,
        control: ControlParts,
    ) -> Self {
        Self {
            core: ConnectionCore::new(id, orchestrator, cmd_rx, budget, state, opened_streams),
            transport,
            control_parts: Some(control),
        }
    }

    pub(crate) fn state_reader(&self) -> StateReader<S::State> {
        self.core.state.subscribe()
    }
}

// `Connection` behaves like `ConnectionCore` for field access: `self.slots`,
// `self.orchestrator`, `self.tasks`, `self.group`, `self.budget`, `self.state`,
// `self.opened_streams`, `self.cmd_rx`, `self.id` all resolve through `Deref`.
impl<S: ServiceRole> Deref for Connection<S> {
    type Target = ConnectionCore<S>;
    fn deref(&self) -> &Self::Target {
        &self.core
    }
}

impl<S: ServiceRole> DerefMut for Connection<S> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.core
    }
}
