//! Miscellaneous UI state: search, notifications, file previews, popups.

use rustc_hash::FxHashMap;

pub use crate::voxy_ui::data::types::{
    FilePreviewState, InspectedUserPopup, MediaGalleryItem, NotificationItem, PaneContextState,
    PreviewMediaKind, SearchContext, UploadQueueItem,
};

/// UI sub-store — owns `search_context`, `search_query`, `popup_context_rect`,
/// `green_outline_chat_id`, `local_search_chat_id`, `local_search_query`,
/// `local_file_chat_id`, `active_dialog_rect`, `embedded_rects`,
/// `pane_contexts`, `active_surface_key`, `notifications`, `next_notif_id`,
/// `upload_queue`, `media_gallery`, `next_upload_id`, `user_notes`,
/// `file_preview`, `group_profile_overlay_chat_id`, `inspected_user`,
/// `inspect_seq`.
#[derive(Clone, Debug, Default)]
pub struct UiStore {
    pub search_context: SearchContext,
    pub search_query: String,
    pub popup_context_rect: Option<[f32; 4]>,
    pub green_outline_chat_id: Option<u64>,
    pub local_search_chat_id: Option<u64>,
    pub local_search_query: String,
    pub local_file_chat_id: Option<u64>,
    pub active_dialog_rect: Option<[f32; 4]>,
    pub embedded_rects: FxHashMap<String, [f32; 4]>,
    pub pane_contexts: FxHashMap<String, PaneContextState>,
    pub active_surface_key: Option<String>,
    pub notifications: Vec<NotificationItem>,
    pub next_notif_id: u64,
    pub upload_queue: Vec<UploadQueueItem>,
    pub media_gallery: Vec<MediaGalleryItem>,
    pub next_upload_id: u64,
    pub user_notes: FxHashMap<String, String>,
    pub file_preview: Option<FilePreviewState>,
    pub group_profile_overlay_chat_id: Option<u64>,
    pub inspected_user: Option<InspectedUserPopup>,
    pub inspect_seq: u64,
}
