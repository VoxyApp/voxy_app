//! Miscellaneous UI state: search, notifications, file previews, popups.

use rustc_hash::FxHashMap;

use crate::voxy_ui::components::TransferState;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SearchContext {
    #[default]
    ChatList,
    SingleChat(u64),
    Servers,
    GlobalEverywhere,
}

#[derive(Clone, Debug)]
pub struct NotificationItem {
    pub id: u64,
    pub initials: String,
    pub is_system: bool,
    pub title: String,
    pub body: String,
    pub mention_user: Option<String>,
    pub chat_tag: Option<String>,
    pub chat_id: Option<u64>,
    pub time_ago: String,
    pub unread: bool,
}

#[derive(Clone, Debug)]
pub struct UploadQueueItem {
    pub id: u64,
    pub badge: String,
    pub name: String,
    pub size_label: String,
    pub state: TransferState,
}

#[derive(Clone, Debug)]
pub struct MediaGalleryItem {
    pub id: u64,
    pub name: String,
    pub size_label: String,
    pub selected: bool,
    pub failed: bool,
}

#[derive(Clone, Debug)]
pub struct FilePreviewState {
    pub file_name: String,
    pub size_label: String,
    pub kind: PreviewMediaKind,
    pub text_body: String,
    pub video_playing: bool,
    pub video_progress: f32,
    pub context_rect: Option<[f32; 4]>,
    pub image_zoom: f32,
}

impl PartialEq for FilePreviewState {
    fn eq(&self, other: &Self) -> bool {
        self.file_name == other.file_name
            && self.size_label == other.size_label
            && self.kind == other.kind
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PreviewMediaKind {
    Text,
    Image,
    Video,
}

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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaneContextState {
    pub draft: String,
    pub staged_files: Vec<(String, String)>,
    pub attach_menu_open: bool,
    pub file_preview: Option<FilePreviewState>,
    pub search_open: bool,
    pub search_query: String,
    pub rect: Option<[f32; 4]>,
}

#[derive(Clone, Debug)]
pub struct InspectedUserPopup {
    pub name: String,
    pub username: String,
    pub initials: String,
    pub role: String,
    pub status_text: String,
    pub volume: f32,
    pub muted_locally: bool,
    pub detailed_open: bool,
    pub linked_chat_id: Option<u64>,
    pub anchor_pos: Option<[f32; 2]>,
}
