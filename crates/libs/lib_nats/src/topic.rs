// lib_nats/src/topic.rs

use crate::message::{MessageState, NatsMessage, NatsMessageType};
use bytes::Bytes;
use lib_protocol::envelope::ServiceKind;

pub trait ServiceTopics: Send + Sync + 'static {
    /// Какой ServiceKind описывает этот набор топиков.
    /// Нужен, чтобы на этапе компиляции/отладки поймать
    /// рассинхрон между target сообщения и выбранным маркером.
    const KIND: ServiceKind;

    const COMMAND: &'static str;
    const EVENT: &'static str;
    const ALL: &'static str;

    const JS_COMMAND: &'static str;
    const JS_EVENT: &'static str;
    const JS_ALL: &'static str;

    #[inline(always)]
    fn topic_for(msg_type: NatsMessageType) -> &'static str {
        match msg_type {
            NatsMessageType::Command => Self::COMMAND,
            NatsMessageType::Event => Self::EVENT,
        }
    }

    #[inline(always)]
    fn js_topic_for(msg_type: NatsMessageType) -> &'static str {
        match msg_type {
            NatsMessageType::Command => Self::JS_COMMAND,
            NatsMessageType::Event => Self::JS_EVENT,
        }
    }
}

#[macro_export]
macro_rules! service_topics {
    ($ty:ty, $kind:expr, $name:literal) => {
        impl $crate::topic::ServiceTopics for $ty {
            const KIND: lib_protocol::envelope::ServiceKind = $kind;

            const COMMAND: &'static str = concat!("core.", $name, ".command");
            const EVENT: &'static str = concat!("core.", $name, ".event");
            const ALL: &'static str = concat!("core.", $name, ".*");

            const JS_COMMAND: &'static str = concat!("js.", $name, ".command");
            const JS_EVENT: &'static str = concat!("js.", $name, ".event");
            const JS_ALL: &'static str = concat!("js.", $name, ".*");
        }
    };
}
