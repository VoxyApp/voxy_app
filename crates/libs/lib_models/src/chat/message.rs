use bytes::Bytes;
use lib_protocol::identifiers::{MessageId, UserId};
use serde::{Deserialize, Serialize};

use crate::chat::ChatTarget;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: MessageId,
    pub target: ChatTarget,
    pub user_id: UserId,
    pub content: Bytes,
    pub created_at: i64,
    pub edited_at: Option<i64>,
    pub reply_to: Option<MessageId>,
}
