//! VoiceControl-сервис.

mod bus;
mod command;
mod event;
mod kind;

pub use bus::{EventBus, EventBusHandler, EventBusSender, EventPublisher, EventStreamAsync};
pub use command::{VoiceControlCommand, VoiceControlCommandType};
pub use event::{
    ClientId, ErrorCode, PeerInfo, RoomSnapshot, SourceInfo, VoiceControlEvent,
    VoiceControlEventType,
};
pub use kind::*;

use lib_protocol::envelope::{ServiceKind, ServiceTrait, ServiceTypeTrait};

use crate::ServiceType;

pub struct VoiceControlService;

impl ServiceTrait for VoiceControlService {
    type Command = VoiceControlCommand;
    type Event = VoiceControlEvent;
}

impl ServiceTypeTrait for VoiceControlService {
    const SERVICE: ServiceKind = ServiceType::Sfu.kind();
}
