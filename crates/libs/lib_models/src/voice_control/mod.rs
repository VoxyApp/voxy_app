//! VoiceControl-сервис.

mod bus;
mod command;
mod event;

pub use bus::{EventBus, EventBusHandler, EventBusSender, EventPublisher, EventStreamAsync};
pub use command::{VoiceControlCommand, VoiceControlCommandType};
pub use event::{
    ClientId, ErrorCode, PeerInfo, RoomSnapshot, SourceInfo, VoiceControlEvent,
    VoiceControlEventType,
};

use lib_protocol::envelope::Service;
use lib_protocol::types::ServiceType;

pub struct VoiceControlService;

impl Service for VoiceControlService {
    const SERVICE: ServiceType = ServiceType::VoiceControl;
    type Command = VoiceControlCommand;
    type Event = VoiceControlEvent;
}
