//! Shared UI state types extracted from the monolithic `data_manager.rs`.
//!
//! These types are used by `data_manager.rs` (the `DataManager` facade),
//! `data/mock.rs`, `data/message_view.rs`, `dock/`, `screens/`, and `store/`.

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;
use rustc_hash::FxHashMap;

use crate::voxy_ui::components::icons::VoxyIcon;
use crate::voxy_ui::messages::{HeightCache, Master, MessageWindow, ScrollTracker, WindowView};
use crate::voxy_ui::theme::{Palette, VoxyTheme};
use egui::Color32;
use lib_protocol::identifiers::{IdUuid, MessageId, Uuid};

// ---------------------------------------------------------------------------
// Screens / navigation
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum AppScreen {
    Login,
    TwoFactor,
    Register,
    Loading,
    Chats,
    ChatThread(u64),
    Search,
    Notifications,
    Profile,
    GroupProfile(u64),
    Servers,
    Voice,
    #[cfg(not(target_arch = "wasm32"))]
    Camera,
    #[cfg(target_os = "linux")]
    Screen,
    UiKit,
}

impl AppScreen {
    pub fn title(self) -> &'static str {
        match self {
            Self::Login => "Вход",
            Self::TwoFactor => "2FA / TOTP",
            Self::Register => "Регистрация",
            Self::Loading => "Загрузка",
            Self::Chats => "Чаты",
            Self::ChatThread(_) => "Чат",
            Self::Search => "Поиск",
            Self::Notifications => "Уведомления",
            Self::Profile => "Профиль",
            Self::GroupProfile(_) => "Профиль чата",
            Self::Servers => "Сервера",
            Self::Voice => "Звонок",
            #[cfg(not(target_arch = "wasm32"))]
            Self::Camera => "Камера",
            #[cfg(target_os = "linux")]
            Self::Screen => "Экран",
            Self::UiKit => "Гайдлайн",
        }
    }
}

#[derive(Clone, Debug)]
pub enum ScreenNavAction {
    OpenScreen(AppScreen),
    OpenChat(u64),
    OpenGroupProfile(u64),
    StartCall { chat_id: u64, title: String },
    StartServerCall { channel_id: u64, title: String },
    OpenPreferences,
    CloseScreen(AppScreen),
    OpenMediaPlayer(Option<u64>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChatTab {
    All,
    Personal,
    Work,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BottomNavTab {
    Chats,
    Servers,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReadReceipt {
    None,
    Sent,
    Read,
}

// ---------------------------------------------------------------------------
// Reactions / search / preview
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReactionKind {
    Like,
    Heart,
    Fire,
    Laugh,
    Rocket,
}

impl ReactionKind {
    pub const ALL: [ReactionKind; 5] = [
        ReactionKind::Like,
        ReactionKind::Heart,
        ReactionKind::Fire,
        ReactionKind::Laugh,
        ReactionKind::Rocket,
    ];

    pub fn icon(self) -> VoxyIcon {
        match self {
            ReactionKind::Like => VoxyIcon::ThumbUp,
            ReactionKind::Heart => VoxyIcon::Heart,
            ReactionKind::Fire => VoxyIcon::Flame,
            ReactionKind::Laugh => VoxyIcon::SmilePlus,
            ReactionKind::Rocket => VoxyIcon::Rocket,
        }
    }

    pub fn accent(self, theme: &VoxyTheme) -> Color32 {
        match self {
            ReactionKind::Like => theme.accent,
            ReactionKind::Heart => Palette::RED_500,
            ReactionKind::Fire => Palette::AMBER_500,
            ReactionKind::Laugh => Palette::AMBER_500,
            ReactionKind::Rocket => Palette::BLUE_500,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SearchContext {
    #[default]
    ChatList,
    SingleChat(u64),
    Servers,
    GlobalEverywhere,
}

impl SearchContext {
    pub fn title(self, chats: &[ChatPreview]) -> String {
        match self {
            Self::ChatList => "Поиск по чатам".into(),
            Self::SingleChat(cid) => {
                let name = chats
                    .iter()
                    .find(|c| c.id == cid)
                    .map(|c| c.title.as_str())
                    .unwrap_or("чату");
                format!("Поиск в чате «{name}»")
            }
            Self::Servers => "Поиск по серверам".into(),
            Self::GlobalEverywhere => "Глобальный поиск".into(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PreviewMediaKind {
    Text,
    Image,
    Video,
}

// ---------------------------------------------------------------------------
// UI state structs
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EmbeddedSurfaceRect {
    pub rect: [f32; 4],
    pub parent_rect: Option<[f32; 4]>,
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

#[derive(Clone, Debug, PartialEq)]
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

impl FilePreviewState {
    pub fn from_file(name: &str, size_label: &str) -> Self {
        let lower = name.to_lowercase();
        let kind = if lower.ends_with(".mp4")
            || lower.ends_with(".webm")
            || lower.ends_with(".mov")
            || lower.ends_with(".mkv")
            || lower.ends_with(".avi")
        {
            PreviewMediaKind::Video
        } else if lower.ends_with(".png")
            || lower.ends_with(".jpg")
            || lower.ends_with(".jpeg")
            || lower.ends_with(".svg")
            || lower.ends_with(".webp")
        {
            PreviewMediaKind::Image
        } else {
            PreviewMediaKind::Text
        };

        let text_body = match kind {
            PreviewMediaKind::Text => {
                if lower.ends_with(".json") {
                    concat!(
                        "{\n",
                        "  \"theme\": \"Espresso Warm Dark\",\n",
                        "  \"version\": \"2.4.0\",\n",
                        "  \"surfaces\": {\n",
                        "    \"canvas\": \"#141210\",\n",
                        "    \"surface\": \"#1E1B19\",\n",
                        "    \"card\": \"#242120\",\n",
                        "    \"element\": \"#2E2A27\"\n",
                        "  },\n",
                        "  \"accents\": {\n",
                        "    \"primary\": \"#38A169\",\n",
                        "    \"online\": \"#22C55E\",\n",
                        "    \"danger\": \"#CF5C5C\",\n",
                        "    \"warning\": \"#EAB308\"\n",
                        "  }\n",
                        "}\n"
                    )
                    .to_string()
                } else {
                    format!(
                        "// Файл: {name} ({size_label})\nuse std::sync::Arc;\n\npub struct AudioFrameRouter {{\n    pub sample_rate: u32,\n    pub channels: u8,\n    pub jitter_target_ms: u16,\n}}\n"
                    )
                }
            }
            PreviewMediaKind::Image => {
                format!("Изображение: {name} • {size_label} • 1920x1080 RGBA")
            }
            PreviewMediaKind::Video => format!("Видеоролик: {name} • {size_label} • 1080p 60 FPS"),
        };

        Self {
            file_name: name.to_string(),
            size_label: size_label.to_string(),
            kind,
            text_body,
            video_playing: true,
            video_progress: 0.28,
            context_rect: None,
            image_zoom: 1.0,
        }
    }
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

// ---------------------------------------------------------------------------
// Message / chat types
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum MessageAttachment {
    VoiceNote {
        duration_secs: u32,
        samples: Vec<f32>,
    },
    File {
        name: String,
        size_label: String,
    },
}

/// Беседа с лентой сообщений.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum ConvKey {
    Chat(u64),
    Channel { server_idx: usize, channel_id: u64 },
}

/// Вью ленты: беседа + контекст панели (один чат может быть открыт в нескольких панелях).
pub type ViewKey = (ConvKey, u64);

pub type MessageMaster = Master<MessageId, ChatMessageItem>;

/// Состояние одной панели ленты. Живёт, пока панель рисуется; перестала рисоваться —
/// удаляется (`prune_message_views`), и менеджер больше её не уведомляет.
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

/// Всё, что нужно нарисовать за кадр: окна и размеры спейсеров вокруг них.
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

/// Отчёт об отрисованном кадре для [`DataManager::end_message_view`].
pub struct ViewReport {
    pub positions: Vec<(MessageId, f32, f32)>,
    pub offset: f32,
    pub viewport_h: f32,
    pub content_h: f32,
    pub content_w: f32,
}

pub fn master_ref<'a>(
    chats: &'a FxHashMap<u64, MessageMaster>,
    servers: &'a [ServerItem],
    conv: ConvKey,
) -> Option<&'a MessageMaster> {
    match conv {
        ConvKey::Chat(id) => chats.get(&id),
        ConvKey::Channel {
            server_idx,
            channel_id,
        } => servers
            .get(server_idx)?
            .messages_by_channel
            .get(&channel_id),
    }
}

pub fn master_mut<'a>(
    chats: &'a mut FxHashMap<u64, MessageMaster>,
    servers: &'a mut [ServerItem],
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
        ConvKey::Channel {
            server_idx,
            channel_id,
        } => {
            let map = &mut servers.get_mut(server_idx)?.messages_by_channel;
            if create {
                Some(map.entry(channel_id).or_default())
            } else {
                map.get_mut(&channel_id)
            }
        }
    }
}

/// Id следующего сообщения. Мок: последний id + 1. В реальном приложении id приходит с сервера.
#[derive(Clone, Debug)]
pub struct ChatMessageItem {
    pub id: MessageId,
    pub author: String,
    pub is_own: bool,
    pub text: String,
    pub timestamp: String,
    pub attachment: Option<MessageAttachment>,
    pub reactions: Vec<(ReactionKind, u32, bool)>,
}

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

#[derive(Clone, Debug, Default)]
pub struct UserProfile {
    pub full_name: String,
    pub username: String,
    pub role: String,
    pub initials: String,
    pub online: bool,
    pub audio_quality_kbps: u32,
    pub hw_accel: bool,
    pub notifications_enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct AuthState {
    pub logged_in: bool,
    pub login_email: String,
    pub login_password: String,
    pub login_error: Option<String>,
    pub totp_code: String,
    pub totp_error: Option<String>,
    pub reg_full_name: String,
    pub reg_username: String,
    pub reg_password: String,
    pub reg_accept_terms: bool,
    pub reg_error: Option<String>,
    pub loading_progress: f32,
    pub loading_step: usize,
    pub loading_status: String,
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
    pub state: crate::voxy_ui::TransferState,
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
pub struct VoiceParticipant {
    pub name: String,
    pub volume: f32,
}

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

#[derive(Clone, Debug)]
pub struct ActiveCallState {
    pub active: bool,
    pub is_server_call: bool,
    pub overlay_over_chat: bool,
    pub close_voice_tab_requested: bool,
    pub chat_id: u64,
    pub peer_name: String,
    pub peer_initials: String,
    pub participants: Vec<String>,
    pub started_at: f64,
    pub mic_muted: bool,
    pub cam_enabled: bool,
    pub cam_setup_open: bool,
    pub cam_device_idx: usize,
    pub cam_resolution_idx: usize,
    pub cam_mirror: bool,
    pub cam_blur_bg: bool,
}

impl Default for ActiveCallState {
    fn default() -> Self {
        Self {
            active: false,
            is_server_call: false,
            overlay_over_chat: false,
            close_voice_tab_requested: false,
            chat_id: 1,
            peer_name: "Аня Соколова".into(),
            peer_initials: "АС".into(),
            participants: vec![
                "Аня Соколова".into(),
                "Кирилл Петров".into(),
                "Дмитрий Волков".into(),
                "Вадим Морозов".into(),
            ],
            started_at: 0.0,
            mic_muted: false,
            cam_enabled: false,
            cam_setup_open: false,
            cam_device_idx: 0,
            cam_resolution_idx: 0,
            cam_mirror: true,
            cam_blur_bg: false,
        }
    }
}
