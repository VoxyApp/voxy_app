//! Mock-history helpers extracted from `data_manager.rs`.
//!
//! These support the message-view pagination tests and the "fake" server
//! that pretends to have 3000 messages of history.

use crate::voxy_ui::data::types::ChatMessageItem;
use crate::voxy_ui::messages::Master;
use lib_protocol::identifiers::{IdUuid, MessageId};

/// How many "imaginary" messages the scrollbar shows above loaded history
/// while older messages still exist on the server.
pub const FAKE_HISTORY_MESSAGES: f32 = 60.0;

/// Total mock history size.
pub const MOCK_HISTORY_TOTAL: usize = 3000;
pub const MOCK_FIRST_PAGE: usize = 40;
pub const MOCK_OLDER_PAGE: usize = 40;
pub const MOCK_LATENCY_SECS: f64 = 0.25;
pub const MOCK_ID_BASE: u128 = 1_000_000;

/// How much history still "lives on the server" and whether a page load is in flight.
#[derive(Clone, Copy, Debug)]
pub struct MockHistory {
    pub seeded: bool,
    pub remaining: usize,
    pub ready_at: Option<f64>,
}

impl MockHistory {
    pub fn new() -> Self {
        Self {
            seeded: false,
            remaining: MOCK_HISTORY_TOTAL,
            ready_at: None,
        }
    }
}

pub use crate::message_server::generator::{SimpleRng, mock_message};

pub fn mock_message_id(n: usize) -> MessageId {
    MessageId::from_u128(MOCK_ID_BASE + 1 + n as u128)
}

pub fn next_message_id(
    master: &crate::voxy_ui::message_store::SegmentedMaster<MessageId, ChatMessageItem>,
) -> MessageId {
    let last = master
        .last()
        .map(|(id, _)| id.as_uuid().as_u128())
        .unwrap_or(MOCK_ID_BASE);
    MessageId::from_u128(last + 1)
}
