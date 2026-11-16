//! Chat-сервис.

mod command;
mod event;
mod kind;
mod message;
mod topics;

pub use command::{ChatCommand, ChatCommandType, ChatType};
pub use event::{ChatEvent, ChatEventType, ChatTarget};
pub use kind::*;
pub use message::ChatMessage;

use lib_protocol::envelope::{ServiceKind, ServiceTrait};

use crate::ServiceType;

pub struct ChatService;

impl ServiceTrait for ChatService {
    const SERVICE: ServiceKind = ServiceType::Chat.kind();
    type Command = ChatCommand;
    type Event = ChatEvent;
}
