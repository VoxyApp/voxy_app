//! Внутренние каналы SFU: команды координатору и акторам.

use crate::{Error, Result};
use crossfire::mpsc;
use crossfire::oneshot::TxOneshot;
use lib_protocol::Identity;
use lib_protocol::identifiers::RequestId;
use lib_quic::{Session, bus::VoicePublisher};
use lib_services::voice_control::{ClientId, EventStreamAsync, RoomSnapshot, VoiceControlCommand};

// ============================================================
// Type aliases
// ============================================================

pub type OwnedCmdTx = crossfire::MTx<mpsc::Array<OwnedCommand>>;
pub type OwnedCmdRx = crossfire::Rx<mpsc::Array<OwnedCommand>>;
pub type OwnedCmdRxAsync = crossfire::AsyncRx<mpsc::Array<OwnedCommand>>;

pub type RoomCmdTx = crossfire::MTx<mpsc::Array<RoomCommand>>;
pub type RoomCmdTxAsync = crossfire::MAsyncTx<mpsc::Array<RoomCommand>>;
pub type RoomCmdRxAsync = crossfire::AsyncRx<mpsc::Array<RoomCommand>>;

pub type RegisterReply = TxOneshot<Result<RegisteredClient>>;

// ============================================================
// IncomingVoice ← RoomCoordinator
// ============================================================

pub enum OwnedCommand {
    Add {
        identity: Identity,
        publisher: VoicePublisher,
    },
    Remove {
        identity: Identity,
    },
}

// ============================================================
// RoomCoordinator ← RoomSender
// ============================================================

pub enum RoomCommand {
    RegisterClient {
        client_id: ClientId,
        display_name: String,
        session: Session,
        owned_cmd_tx: OwnedCmdTx,
        reply: RegisterReply,
    },
    Dispatch {
        client_id: ClientId,
        request_id: Option<RequestId>,
        command: VoiceControlCommand,
    },
    UnregisterClient {
        client_id: ClientId,
    },
    Shutdown,
}

pub struct RegisteredClient {
    pub snapshot: RoomSnapshot,
    pub event_stream: EventStreamAsync,
}
