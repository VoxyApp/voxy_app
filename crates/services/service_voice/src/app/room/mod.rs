mod participant;

use crate::app::room::participant::ParticipantHandle;
use lib_protocol::identifiers::{ConnectionId, RoomId};
use lib_quic::bus::VoiceBusHandler;
use rustc_hash::FxHashMap;

pub struct Room {
    id: RoomId,
    participants: FxHashMap<ConnectionId, ParticipantHandle>,
    bus: VoiceBusHandler,
}

impl Room {}

pub struct RoomHandle {}
