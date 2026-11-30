//! Server-related state: server list, channels, per-channel messages.

use std::sync::Arc;

use indexmap::IndexMap;
use rustc_hash::FxHashMap;

use crate::voxy_ui::ChatMessageItem;
use lib_protocol::identifiers::MessageId;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ServerChannelKind {
    Text,
    Voice,
}

#[derive(Clone, Debug)]
pub struct ServerChannel {
    pub id: u64,
    pub name: String,
    pub kind: ServerChannelKind,
    pub unread: u32,
    pub active_users: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ServerItem {
    pub id: u64,
    pub name: String,
    pub badge: String,
    pub members_online: u32,
    pub channels: Vec<ServerChannel>,
    pub messages_by_channel: FxHashMap<u64, IndexMap<MessageId, Arc<ChatMessageItem>>>,
}

#[derive(Clone, Debug, Default)]
pub struct ServerStore {
    pub servers: Vec<ServerItem>,
    pub selected_server_id: Option<u64>,
    pub server_list_collapsed: bool,
    pub selected_server_channel_id: Option<u64>,
}
