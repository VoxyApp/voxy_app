mod open;
mod supervisor;

use std::sync::Arc;

use lib_auth::token::keystore::KeyStore;
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::{StateReader, StateWriter};
use lib_quic::Session;
use lib_services::gateway::OpenedStream;
use lib_services::stream::StreamType;
use lib_services::stream::kinds::{ControlReader, ControlWriter};
use lib_services::stream::topology::StreamGroup;
use rustc_hash::FxHashMap;
use tokio::task::JoinSet;

use crate::Result;
use crate::app::channel::{ConnCmdRxAsync, ServiceCmdTxAsync, StreamEventTx};
use crate::app::client::ServiceClient;
use crate::app::ids::StreamBudget;
use crate::app::state::ConnectionState;

pub struct Slot {
    pub ty: StreamType,
    pub tx: StreamEventTx,
}

/// Control-stream parts handed over from the handshake, consumed in `on_open`.
pub struct ControlParts {
    pub reader: ControlReader,
    pub writer: ControlWriter,
    pub stream_id: StreamId,
}

pub struct Connection {
    pub(crate) id: ConnectionId,
    pub(crate) session: Session,
    pub(crate) service: ServiceClient,
    pub(crate) cmd_rx: ConnCmdRxAsync,
    pub(crate) tasks: JoinSet<(StreamId, StreamType)>,
    pub(crate) slots: FxHashMap<StreamId, Slot>,
    /// Master / children topology. Master = Control; children = VoiceControl.
    pub(crate) group: StreamGroup,
    pub(crate) budget: StreamBudget,
    pub(crate) state: StateWriter<ConnectionState>,
    pub(crate) opened_streams: Vec<OpenedStream>,
    pub(crate) control_parts: Option<ControlParts>,
}

impl Connection {
    pub fn new(
        id: ConnectionId,
        session: Session,
        service: ServiceClient,
        cmd_rx: ConnCmdRxAsync,
        budget: StreamBudget,
        state: StateWriter<ConnectionState>,
        opened_streams: Vec<OpenedStream>,
        control: ControlParts,
    ) -> Self {
        Self {
            id,
            session,
            service,
            cmd_rx,
            tasks: JoinSet::new(),
            slots: FxHashMap::default(),
            group: StreamGroup::new(),
            budget,
            state,
            opened_streams,
            control_parts: Some(control),
        }
    }

    pub(crate) fn count(&self, ty: StreamType) -> u8 {
        self.slots.values().filter(|s| s.ty == ty).count() as u8
    }

    pub(crate) fn state_reader(&self) -> StateReader<ConnectionState> {
        self.state.subscribe()
    }
}

#[derive(Clone)]
pub struct InnerState {
    pub(crate) service: ServiceClient,
    pub(crate) ks: Arc<KeyStore>,
}

impl InnerState {
    pub fn new(service_tx: ServiceCmdTxAsync, ks: Arc<KeyStore>) -> Self {
        Self {
            service: ServiceClient::new(service_tx),
            ks,
        }
    }
}
