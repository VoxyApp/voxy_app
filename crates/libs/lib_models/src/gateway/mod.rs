mod command;
mod event;

pub use command::{GatewayCommand, GatewayCommandType};
pub use event::{AuthUpdateReason, GatewayEvent, GatewayEventType, ProtocolVersions};

use lib_protocol::envelope::{ServiceKind, ServiceTrait, ServiceTypeTrait};

use crate::ServiceType;

pub struct GatewayService;

impl ServiceTrait for GatewayService {
    type Command = GatewayCommand;
    type Event = GatewayEvent;
}

impl ServiceTypeTrait for GatewayService {
    const SERVICE: ServiceKind = ServiceType::Gateway.kind();
}
