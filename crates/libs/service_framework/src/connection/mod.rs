mod open;
mod supervisor;

use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::{StateReader, StateWriter};
use lib_quic::Session;
use lib_quic::stream::opened::{OpenedStream, OpenedStreams};
use lib_quic::stream::{Kind, StreamGroup};
use rustc_hash::FxHashMap;
use tokio::task::JoinSet;

use crate::channel::{ConnCmdRx, StreamEventTx};
use crate::client::OrchestratorClient;
use crate::role::{ServiceRole, StreamBudget};
use crate::stream::{ControlReader, ControlWriter};

pub struct Slot<S: ServiceRole> {
    pub kind: Kind,
    pub tx: StreamEventTx<S>,
}

pub struct ControlParts {
    pub reader: ControlReader,
    pub writer: ControlWriter,
    pub stream_id: StreamId,
}

pub struct Connection<S: ServiceRole> {
    pub(crate) id: ConnectionId,
    pub(crate) session: Session,
    pub(crate) orchestrator: OrchestratorClient<S>,
    pub(crate) cmd_rx: ConnCmdRx<S>,
    pub(crate) tasks: JoinSet<(StreamId, Kind)>,
    pub(crate) slots: FxHashMap<StreamId, Slot<S>>,
    pub(crate) group: StreamGroup,
    pub(crate) budget: StreamBudget,
    pub(crate) state: StateWriter<S::State>,
    pub(crate) opened_streams: OpenedStreams,
    pub(crate) control_parts: Option<ControlParts>,
}

impl<S: ServiceRole> Connection<S> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: ConnectionId,
        session: Session,
        orchestrator: OrchestratorClient<S>,
        cmd_rx: ConnCmdRx<S>,
        budget: StreamBudget,
        state: StateWriter<S::State>,
        opened_streams: OpenedStreams,
        control: ControlParts,
    ) -> Self {
        Self {
            id,
            session,
            orchestrator,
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

    pub(crate) fn state_reader(&self) -> StateReader<S::State> {
        self.state.subscribe()
    }
}
