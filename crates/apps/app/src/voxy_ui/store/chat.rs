//! Chat-related state: chat list, messages, selected chat, drafts.

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;
use rustc_hash::FxHashMap;

use crate::voxy_ui::ChatMessageItem;
use lib_protocol::identifiers::MessageId;

#[derive(Clone, Debug)]
pub struct GroupMember {
    pub name: String,
    pub username: String,
    pub initials: String,
    pub role: String,
    pub online: bool,
}

#[derive(Clone, Debug)]
pub struct ChatPreview {
    pub id: u64,
    pub title: String,
    pub initials: Option<String>,
    pub sender_prefix: Option<String>,
    pub preview_text: String,
    pub is_typing: bool,
    pub timestamp: String,
    pub online: bool,
    pub pinned: bool,
    pub muted: bool,
    pub unread_count: u32,
    pub receipt: ReadReceipt,
    pub category: ChatTab,
    pub is_group: bool,
    pub description: String,
    pub members: Vec<GroupMember>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChatTab {
    All,
    Personal,
    Work,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReadReceipt {
    None,
    Sent,
    Read,
}

#[derive(Clone, Debug)]
pub struct ContactItem {
    pub id: u64,
    pub name: String,
    pub username: String,
    pub initials: String,
    pub role_or_status: String,
    pub online: bool,
    pub favorite: bool,
    pub linked_chat_id: Option<u64>,
}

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
