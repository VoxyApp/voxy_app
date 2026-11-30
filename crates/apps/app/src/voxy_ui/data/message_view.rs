//! Message-view window types extracted from `data_manager.rs`.
//!
//! `MessageView` — per-pane state for the scrollable message ribbon.
//! `ViewFrame` — what to draw for one frame (windows + spacer heights).
//! `ViewReport` — what the UI reports back after drawing a frame.

use std::sync::Arc;

use rustc_hash::FxHashMap;

use crate::voxy_ui::data::types::{ChatMessageItem, ConvKey, ServerItem};
use crate::voxy_ui::messages::{HeightCache, Master, MessageWindow, ScrollTracker, WindowView};
use lib_protocol::identifiers::MessageId;

pub type MessageMaster = Master<MessageId, ChatMessageItem>;

/// Per-pane ribbon state. Lives while the pane is drawn; dropped after two
/// consecutive frames without a draw (`prune_message_views`).
pub struct MessageView {
    pub conv: ConvKey,
    pub view: WindowView<ChatMessageItem>,
    pub heights: HeightCache<MessageId>,
    pub tracker: ScrollTracker<MessageId>,
    pub anchor: Option<MessageId>,
    pub scroll_to: Option<f32>,
    pub fake_above_px: f32,
    pub content_width: f32,
    pub offset_eff: Option<f32>,
    pub anchor_model_y: Option<(MessageId, f32)>,
    pub applied_shift: f32,
    pub positions: Vec<(MessageId, f32, f32)>,
    pub last_frame: u64,
}

impl MessageView {
    pub fn new(conv: ConvKey) -> Self {
        Self {
            conv,
            view: WindowView::new(),
            heights: HeightCache::default(),
            tracker: ScrollTracker::default(),
            anchor: None,
            scroll_to: None,
            fake_above_px: 0.0,
            content_width: 0.0,
            offset_eff: None,
            anchor_model_y: None,
            applied_shift: 0.0,
            positions: Vec::new(),
            last_frame: 0,
        }
    }
}

/// Everything needed to draw one frame: windows and spacer heights around them.
pub struct ViewFrame {
    pub windows: [Option<Arc<MessageWindow<ChatMessageItem>>>; 3],
    pub above_px: f32,
    pub below_px: f32,
    pub scroll_to: Option<f32>,
    pub is_empty: bool,
    pub loading_older: bool,
    pub positions: Vec<(MessageId, f32, f32)>,
    pub content_width: f32,
    pub residual_scroll: Option<f32>,
}

impl ViewFrame {
    pub fn messages(&self) -> impl Iterator<Item = &Arc<ChatMessageItem>> {
        self.windows.iter().flatten().flat_map(|w| w.iter_filled())
    }
}

/// Report from the drawn frame for [`DataManager::end_message_view`].
pub struct ViewReport {
    pub positions: Vec<(MessageId, f32, f32)>,
    pub offset: f32,
    pub viewport_h: f32,
    pub content_h: f32,
    pub content_w: f32,
}

pub fn master_ref<'a>(
    chats: &'a FxHashMap<u64, MessageMaster>,
    servers: &'a [crate::voxy_ui::data::types::ServerItem],
    conv: ConvKey,
) -> Option<&'a MessageMaster> {
    match conv {
        ConvKey::Chat(id) => chats.get(&id),
        ConvKey::Channel { server_idx, channel_id } => servers
            .get(server_idx)?
            .messages_by_channel
            .get(&channel_id),
    }
}

pub fn master_mut<'a>(
    chats: &'a mut FxHashMap<u64, MessageMaster>,
    servers: &'a mut [crate::voxy_ui::data::types::ServerItem],
    conv: ConvKey,
    create: bool,
) -> Option<&'a mut MessageMaster> {
    match conv {
        ConvKey::Chat(id) => {
            if create {
                Some(chats.entry(id).or_default())
            } else {
                chats.get_mut(&id)
            }
        }
        ConvKey::Channel { server_idx, channel_id } => {
            let map = &mut servers.get_mut(server_idx)?.messages_by_channel;
            if create {
                Some(map.entry(channel_id).or_default())
            } else {
                map.get_mut(&channel_id)
            }
        }
    }
}
