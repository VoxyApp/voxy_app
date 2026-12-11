//! Message-view window types extracted from `data_manager.rs`.
//!
//! `MessageView` — per-pane state for the scrollable message ribbon.
//! `ViewFrame` — what to draw for one frame (windows + spacer heights).
//! `ViewReport` — what the UI reports back after drawing a frame.

use std::sync::Arc;

use crate::voxy_ui::data::types::{ChatMessageItem, ConvKey};
use crate::voxy_ui::messages::{HeightCache, Master, MessageWindow, ScrollTracker, WindowView};
use lib_protocol::identifiers::MessageId;

/// Snapshot of the layout inputs and its results. Lets
/// [`MessageViewStore::layout_message_view`] skip `heights.range_height(...)` when the viewport
/// did not change between frames.
#[derive(Clone, Debug)]
pub(crate) struct CachedViewLayout {
    // Viewport inputs compared at the start of layout:
    pub seg: Option<(crate::voxy_ui::message_store::SegmentKey, u64)>,
    pub width_bits: u32,
    pub span: (usize, usize),
    pub anchor_model_y: Option<(MessageId, f32)>,
    pub offset_eff_bits: Option<u32>,
    pub residual_scroll_bits: Option<u32>,
    // Layout results restored on a hit:
    pub fake_above_px: f32,
    pub fake_below_px: f32,
    pub applied_shift: f32,
    pub above_px: f32,
    pub below_px: f32,
    pub scroll_to: Option<f32>,
}

pub type MessageMaster = crate::voxy_ui::message_store::SegmentedMaster<MessageId, ChatMessageItem>;

/// Per-pane ribbon state. Lives while the pane is drawn; dropped after two
/// consecutive frames without a draw (`prune_message_views`).
#[derive(Debug)]
pub struct MessageView {
    pub conv: ConvKey,
    pub view: WindowView<ChatMessageItem>,
    pub heights: HeightCache<MessageId>,
    pub tracker: ScrollTracker<MessageId>,
    pub anchor: Option<MessageId>,
    pub scroll_to: Option<f32>,
    pub fake_above_px: f32,
    /// Зазор под последним загруженным сообщением, если ниже есть ещё (граница `Open`).
    pub fake_below_px: f32,
    /// Сегмент мастера, в котором сейчас окна вью, и его эпоха (смена — окна пересобираются).
    pub seg: Option<(crate::voxy_ui::message_store::SegmentKey, u64)>,
    pub content_width: f32,
    pub offset_eff: Option<f32>,
    pub anchor_model_y: Option<(MessageId, f32)>,
    pub applied_shift: f32,
    pub positions: Vec<(MessageId, f32, f32)>,
    pub last_frame: u64,
    /// Last layout cache; `None` until the viewport is recomputed, dropped when heights
    /// or content width change.
    pub cached_layout: Option<CachedViewLayout>,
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
            fake_below_px: 0.0,
            seg: None,
            content_width: 0.0,
            offset_eff: None,
            anchor_model_y: None,
            applied_shift: 0.0,
            positions: Vec::new(),
            last_frame: 0,
            cached_layout: None,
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
