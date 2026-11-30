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

impl UiStore {
    pub fn pane_context_mut(&mut self, key: &str) -> &mut PaneContextState {
        self.pane_contexts.entry(key.to_string()).or_default()
    }

    pub fn register_embedded_surface(
        &mut self,
        key: &str,
        rect: egui::Rect,
        parent: Option<egui::Rect>,
    ) -> [f32; 4] {
        let mut r = rect;
        if let Some(p) = parent {
            let min_x = r.min.x.max(p.min.x);
            let min_y = r.min.y.max(p.min.y);
            let max_x = r.max.x.min(p.max.x).max(min_x);
            let max_y = r.max.y.min(p.max.y).max(min_y);
            r = egui::Rect::from_min_max(
                egui::Pos2::new(min_x, min_y),
                egui::Pos2::new(max_x, max_y),
            );
        }
        let arr = [r.min.x, r.min.y, r.max.x, r.max.y];
        self.embedded_rects.insert(key.to_string(), arr);
        self.pane_contexts.entry(key.to_string()).or_default().rect = Some(arr);
        self.active_surface_key = Some(key.to_string());
        self.active_dialog_rect = Some(arr);
        arr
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
