//! Chat-сервис.

mod command;
mod event;
mod kind;
mod message;
mod topics;

pub use command::{ChatCommand, ChatCommandType, ChatType};
pub use event::{ChatEvent, ChatEventType};
pub use kind::*;
pub use message::{ChatMessage, ChatTarget};

use lib_protocol::envelope::{ServiceKind, ServiceTrait, ServiceTypeTrait};

use crate::ServiceType;

pub struct ChatService;

impl ServiceTrait for ChatService {
    type Command = ChatCommand;
    type Event = ChatEvent;
}

impl ServiceTypeTrait for ChatService {
    const SERVICE: ServiceKind = ServiceType::Chat.kind();
}
