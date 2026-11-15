mod command;
mod event;
mod stream;

pub use command::{GatewayCommand, GatewayCommandType};
pub use event::{AuthUpdateReason, GatewayEvent, GatewayEventType, ProtocolVersions};
pub use stream::{OpenedStream, WantedStream};

use lib_protocol::envelope::Service;
use lib_protocol::types::ServiceType;

pub struct GatewayService;

impl Service for GatewayService {
    const SERVICE: ServiceType = ServiceType::Gateway;
    type Command = GatewayCommand;
    type Event = GatewayEvent;
}
