//! Server-related state: server list, channels, per-channel messages.

use std::sync::Arc;

use indexmap::IndexMap;
use rustc_hash::FxHashMap;

use lib_protocol::identifiers::MessageId;

pub use crate::voxy_ui::data::types::{
    ServerChannel, ServerChannelKind, ServerItem,
};

/// Server sub-store — owns `servers`, `selected_server_id`,
/// `server_list_collapsed`, `selected_server_channel_id`,
/// `server_drafts`, `channel_staged_files`.
#[derive(Clone, Debug, Default)]
pub struct ServerStore {
    pub servers: Vec<ServerItem>,
    pub selected_server_id: Option<u64>,
    pub server_list_collapsed: bool,
    pub selected_server_channel_id: Option<u64>,
    pub server_drafts: FxHashMap<u64, String>,
    pub channel_staged_files: FxHashMap<u64, Vec<(String, String)>>,
}

impl ServerStore {
    pub fn selected_server_index(&self) -> Option<usize> {
        let sid = self.selected_server_id?;
        self.servers.iter().position(|s| s.id == sid)
    }
}
