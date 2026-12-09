//! Shared completion contracts and reference-only observer notifications.
//!
//! Required UI queues remain the source of delivery truth. Notifications are
//! published synchronously when `try_recv` / `try_recv_delivery` hands a completion
//! to its consumer, NOT when background work finishes. They do not acknowledge
//! transport delivery and are not a replay log or an atomic storage snapshot.
use crate::message_server::{
    ConversationId, Cursor, HistoryRequest, Page, PendingMessage, SendAck,
};
use lib_bus::{BusKind, OverflowPolicy, Priority};
use lib_protocol::identifiers::MessageId;
use std::sync::Arc;

#[derive(Debug)]
pub struct RuntimeEvent {
    pub request: HistoryRequest,
    pub result: Result<Page, String>,
}

#[derive(Debug)]
pub enum DeliveryEvent {
    Restored(Vec<PendingMessage>),
    Persisted {
        conversation: ConversationId,
        nonce: MessageId,
    },
    Failed {
        conversation: ConversationId,
        nonce: MessageId,
        error: String,
    },
    Accepted(SendAck),
}

/// A storage reference, not a message body or an attachment copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageReference {
    pub conversation: ConversationId,
    pub id: MessageId,
    pub sequence: i64,
    pub revision: i64,
}

/// Invalidation/completion metadata. Consumers resolve content through storage;
/// a history notification describes the delivered window, not a frozen snapshot.
#[derive(Debug)]
pub enum Notification {
    Restored {
        count: usize,
    },
    Persisted {
        conversation: ConversationId,
        nonce: MessageId,
    },
    Accepted {
        nonce: MessageId,
        message: MessageReference,
    },
    Failed {
        conversation: ConversationId,
        nonce: MessageId,
        error: Arc<str>,
    },
    History {
        request: HistoryRequest,
        result: Result<HistoryWindow, Arc<str>>,
    },
}

#[derive(Debug)]
pub struct HistoryWindow {
    pub first: Option<Cursor>,
    pub last: Option<Cursor>,
    pub count: usize,
    pub has_older: bool,
    pub has_newer: bool,
}

/// Every observer receives the same allocation. Cloning never clones content.
#[derive(Debug, Clone)]
pub struct RuntimeNotification(pub Arc<Notification>);

impl BusKind for RuntimeNotification {
    const CHANNEL_CAPACITY: usize = 32;
    const COMMAND_CAPACITY: usize = 32;
    const THREAD_PRIORITY: Priority = Priority::Highest;
    const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Disconnect;
    type InnerCommand = ();
}

impl From<&DeliveryEvent> for RuntimeNotification {
    fn from(event: &DeliveryEvent) -> Self {
        let event = match event {
            DeliveryEvent::Restored(pending) => Notification::Restored {
                count: pending.len(),
            },
            DeliveryEvent::Persisted {
                conversation,
                nonce,
            } => Notification::Persisted {
                conversation: *conversation,
                nonce: *nonce,
            },
            DeliveryEvent::Failed {
                conversation,
                nonce,
                error,
            } => Notification::Failed {
                conversation: *conversation,
                nonce: *nonce,
                error: Arc::from(error.as_str()),
            },
            DeliveryEvent::Accepted(ack) => Notification::Accepted {
                nonce: ack.nonce,
                message: MessageReference {
                    conversation: ack.conversation,
                    id: ack.message.message.id,
                    sequence: ack.message.sequence,
                    revision: ack.message.revision,
                },
            },
        };
        Self(Arc::new(event))
    }
}

impl From<&RuntimeEvent> for RuntimeNotification {
    fn from(event: &RuntimeEvent) -> Self {
        let result = event
            .result
            .as_ref()
            .map(|page| {
                let cursor = |message: &crate::message_server::MessageDto| Cursor {
                    sequence: message.sequence,
                    id: message.message.id,
                };
                HistoryWindow {
                    first: page.messages.first().map(cursor),
                    last: page.messages.last().map(cursor),
                    count: page.messages.len(),
                    has_older: page.has_older,
                    has_newer: page.has_newer,
                }
            })
            .map_err(|error| Arc::from(error.as_str()));
        Self(Arc::new(Notification::History {
            request: event.request,
            result,
        }))
    }
}
