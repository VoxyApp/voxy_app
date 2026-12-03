//! Miscellaneous UI state: search, notifications, file previews, popups.

use rustc_hash::FxHashMap;

pub use crate::voxy_ui::data::types::{
    FilePreviewState, InspectedUserPopup, MediaGalleryItem, NotificationItem, PaneContextState,
    PreviewMediaKind, SearchContext, UploadQueueItem,
};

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
    pub pane_contexts: FxHashMap<String, PaneContextState>,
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

impl UiStore {
    pub fn pane_context_mut(&mut self, key: &str) -> &mut PaneContextState {
        self.pane_contexts.entry(key.to_string()).or_default()
    }

    pub fn open_file_preview(&mut self, name: &str, size_label: &str) {
        self.file_preview = Some(FilePreviewState::from_file(name, size_label));
    }

    pub fn mark_all_notifications_read(&mut self) {
        for n in &mut self.notifications {
            n.unread = false;
        }
    }

    pub fn unread_notifications_count(&self) -> usize {
        self.notifications.iter().filter(|n| n.unread).count()
    }
}
