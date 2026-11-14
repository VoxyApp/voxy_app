mod open;
mod supervisor;

use std::sync::Arc;

use lib_auth::token::keystore::KeyStore;
use lib_protocol::StreamType;
use lib_protocol::identifiers::ConnectionId;
use lib_protocol::state::{StateReader, StateWriter};
use lib_quic::Session;
use rustc_hash::FxHashMap;
use tokio::task::JoinSet;

use crate::Result;
use crate::app::channel::{ConnCmdRxAsync, ServiceCmdTxAsync, StreamEventTx};
use crate::app::client::ServiceClient;
use crate::app::ids::{StreamBudget, StreamKey};
use crate::app::state::ConnectionState;

pub struct Slot {
    pub ty: StreamType,
    pub tx: StreamEventTx,
}

pub struct Connection {
    pub(crate) id: ConnectionId,
    pub(crate) session: Session,
    pub(crate) service: ServiceClient,
    pub(crate) cmd_rx: ConnCmdRxAsync,
    pub(crate) tasks: JoinSet<(StreamKey, StreamType)>,
    pub(crate) slots: FxHashMap<StreamKey, Slot>,
    pub(crate) next_key: u64,
    pub(crate) budget: StreamBudget,
    pub(crate) state: StateWriter<ConnectionState>,
}

impl Connection {
    pub fn new(
        id: ConnectionId,
        session: Session,
        service: ServiceClient,
        cmd_rx: ConnCmdRxAsync,
        budget: StreamBudget,
        state: StateWriter<ConnectionState>,
    ) -> Self {
        Self {
            id,
            session,
            service,
            cmd_rx,
            tasks: JoinSet::new(),
            slots: FxHashMap::default(),
            next_key: 0,
            budget,
            state,
        }
    }

    pub(crate) fn alloc_key(&mut self) -> StreamKey {
        let k = StreamKey(self.next_key);
        self.next_key += 1;
        k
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
