use crate::app::connection::ConnectionHandle;
use crate::app::room::RoomHandle;
use crate::{Error, Result};
use connection::Connection;
use lib_protocol::ResumeHash;
use lib_protocol::crypto::hash::Sha256Hash;
use lib_protocol::crypto::secret::Secret32;
use lib_protocol::handler::Handler;
use lib_protocol::handler::HandlerSync;
use lib_protocol::identifiers::ConnectionId;
use lib_protocol::identifiers::{RoomId, UserId};
use lib_quic::Session;
use room::Room;
use rustc_hash::FxHashMap;

mod channel;
mod connection;
mod room;

pub mod client;

pub use channel::{
    ServiceCmdRx, ServiceCmdRxAsync, ServiceCmdTx, ServiceCmdTxAsync, ServiceCommand,
};
pub use connection::{InnerState, handle_connection};

pub enum VoiceServiceCommand {}
pub enum VoiceServiceEvent {}

pub struct ServiceState {
    connections: FxHashMap<ConnectionId, ConnectionHandle>,
    rooms: FxHashMap<RoomId, RoomHandle>,
    resume: FxHashMap<ResumeHash, ConnectionId>,
}

impl ServiceState {
    pub fn new() -> Self {
        Self {
            connections: FxHashMap::default(),
            rooms: FxHashMap::default(),
            resume: FxHashMap::default(),
        }
    }
}

pub struct ServiceHandle {
    handle: tokio::task::JoinHandle<()>,
}

pub struct Service {
    state: ServiceState,

    cmd_rx: ServiceCmdRxAsync,
}

impl Service {
    pub fn new(size: usize) -> (Self, ServiceCmdTxAsync) {
        let (cmd_tx, cmd_rx) = crossfire::mpsc::bounded_async(size);

        (
            Self {
                state: ServiceState::new(),

                cmd_rx,
            },
            cmd_tx,
        )
    }

    pub fn spawn(mut self) -> ServiceHandle {
        let handle = tokio::spawn(self.run_loop());

        ServiceHandle { handle }
    }
}

impl Handler for Service {
    type Error = Error;
    type Message = VoiceServiceCommand;

    async fn handle(&mut self, message: Self::Message) -> Result<bool> {
        todo!()
    }

    async fn receive(&mut self) -> Result<Option<Self::Message>> {
        todo!()
    }
}
