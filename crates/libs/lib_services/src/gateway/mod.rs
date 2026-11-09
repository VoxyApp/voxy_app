//! Gateway-сервис.

mod command;
mod event;

pub use command::{GatewayCommand, GatewayCommandType};
pub use event::{AuthUpdateReason, GatewayEvent, GatewayEventType, ProtocolVersions};

use lib_protocol::envelope::Service;
use lib_protocol::types::ServiceType;

pub struct GatewayService;

impl Service for GatewayService {
    const SERVICE: ServiceType = ServiceType::Gateway;
    type Command = GatewayCommand;
    type Event = GatewayEvent;
}
