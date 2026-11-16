mod command;
mod event;

pub use command::{GatewayCommand, GatewayCommandType};
pub use event::{AuthUpdateReason, GatewayEvent, GatewayEventType, ProtocolVersions};

use lib_protocol::envelope::{ServiceKind, ServiceTrait};

use crate::ServiceType;

pub struct GatewayService;

impl ServiceTrait for GatewayService {
    const SERVICE: ServiceKind = ServiceType::Gateway.kind();
    type Command = GatewayCommand;
    type Event = GatewayEvent;
}
