//! Chat-сервис.

mod command;
mod event;
mod kind;
mod message;

pub use command::{ChatCommand, ChatCommandType, ChatType};
pub use event::{ChatEvent, ChatEventType, ChatTarget};
pub use kind::*;
pub use message::ChatMessage;

use lib_protocol::envelope::Service;
use lib_protocol::types::ServiceType;

pub struct ChatService;

impl Service for ChatService {
    const SERVICE: ServiceType = ServiceType::Chat;
    type Command = ChatCommand;
    type Event = ChatEvent;
}
