//! Chat-related state: chat list, messages, selected chat, drafts.

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;
use rustc_hash::FxHashMap;

use lib_protocol::identifiers::MessageId;

pub use crate::voxy_ui::data::types::{
    ChatMessageItem, ChatPreview, ChatTab, ContactItem, GroupMember, ReadReceipt,
};

/// Chat sub-store — owns `chats`, `messages_by_chat`, `selected_chat_id`,
/// `next_msg_id`, `contacts`, `chat_drafts`, `chat_staged_files`,
/// `search_selected_chat_ids`.
#[derive(Clone, Debug, Default)]
pub struct ChatStore {
    pub chats: Vec<ChatPreview>,
    pub messages_by_chat: FxHashMap<u64, IndexMap<MessageId, Arc<ChatMessageItem>>>,
    pub selected_chat_id: Option<u64>,
    pub next_msg_id: u64,
    pub contacts: Vec<ContactItem>,
    pub chat_drafts: FxHashMap<u64, String>,
    pub chat_staged_files: FxHashMap<u64, Vec<(String, String)>>,
    pub search_selected_chat_ids: HashSet<u64>,
}
