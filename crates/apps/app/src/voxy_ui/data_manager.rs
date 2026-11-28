use std::collections::{HashMap, HashSet};

use crate::voxy_ui::components::TransferState;
use crate::voxy_ui::components::icons::VoxyIcon;
use crate::voxy_ui::theme::{Palette, VoxyTheme};
use egui::Color32;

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
    OpenMediaPlayer(Option<u64>), // Открыть плеер (опциональный chat_id для контекста)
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SearchContext {
    ChatList,
    SingleChat(u64),
    Servers,
    GlobalEverywhere,
}

impl SearchContext {
    pub fn title(self, dm: &DataManager) -> String {
        match self {
            Self::ChatList => "Поиск по чатам".into(),
            Self::SingleChat(cid) => {
                let name = dm
                    .chats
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
            PreviewMediaKind::Image => format!("Изображение: {name} • {size_label} • 1920x1080 RGBA"),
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

#[derive(Clone, Debug)]
pub struct ChatMessageItem {
    pub id: u64,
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

#[derive(Clone, Debug)]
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

#[derive(Clone, Debug)]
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
    pub messages_by_channel: HashMap<u64, Vec<ChatMessageItem>>,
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

pub struct DataManager {
    pub auth: AuthState,
    pub profile: UserProfile,
    pub chats: Vec<ChatPreview>,
    pub messages_by_chat: HashMap<u64, Vec<ChatMessageItem>>,
    pub selected_chat_id: Option<u64>,
    pub next_msg_id: u64,
    pub contacts: Vec<ContactItem>,
    pub search_context: SearchContext,
    pub search_selected_chat_ids: HashSet<u64>,
    pub search_query: String,
    pub popup_context_rect: Option<[f32; 4]>,
    pub green_outline_chat_id: Option<u64>,
    pub local_search_chat_id: Option<u64>,
    pub local_search_query: String,
    pub local_file_chat_id: Option<u64>,
    pub active_dialog_rect: Option<[f32; 4]>,
    pub embedded_rects: std::collections::HashMap<String, [f32; 4]>,
    pub pane_contexts: std::collections::HashMap<String, PaneContextState>,
    pub active_surface_key: Option<String>,
    pub joined_voice_channel_id: Option<u64>,
    pub notifications: Vec<NotificationItem>,
    pub next_notif_id: u64,
    pub upload_queue: Vec<UploadQueueItem>,
    pub media_gallery: Vec<MediaGalleryItem>,
    pub next_upload_id: u64,
    pub voice_channels: Vec<String>,
    pub selected_voice_channel: String,
    pub voice_participants: Vec<VoiceParticipant>,
    pub servers: Vec<ServerItem>,
    pub selected_server_id: Option<u64>,
    pub server_list_collapsed: bool,
    pub selected_server_channel_id: Option<u64>,
    pub chat_drafts: std::collections::HashMap<u64, String>,
    pub chat_staged_files: std::collections::HashMap<u64, Vec<(String, String)>>,
    pub server_drafts: std::collections::HashMap<u64, String>,
    pub channel_staged_files: std::collections::HashMap<u64, Vec<(String, String)>>,
    pub call: ActiveCallState,
    pub inspected_user: Option<InspectedUserPopup>,
    pub inspect_seq: u64,
    pub user_notes: HashMap<String, String>,
    pub file_preview: Option<FilePreviewState>,
    pub group_profile_overlay_chat_id: Option<u64>,
}

impl Default for DataManager {
    fn default() -> Self {
        let mut messages_by_chat = HashMap::new();
        messages_by_chat.insert(
            1,
            vec![
                ChatMessageItem {
                    id: 1,
                    author: "Аня Соколова".into(),
                    is_own: false,
                    text: "Привет @alex_dev! Тимлид сегодня распределил задачи на спринт: мне достались карточки участников и выравнивание вкладок, а тебе — поведение окон и плавная прокрутка.".into(),
                    timestamp: "14:18".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Like, 2, true), (ReactionKind::Fire, 1, false)],
                },
                ChatMessageItem {
                    id: 2,
                    author: "Избранное".into(),
                    is_own: true,
                    text: "Привет @anya! Отличное распределение — я как раз привожу в порядок логику окон, чтобы при ресайзе ничего не прыгало и вкладки можно было свободно перетаскивать.".into(),
                    timestamp: "14:21".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Heart, 2, true)],
                },
                ChatMessageItem {
                    id: 3,
                    author: "Аня Соколова".into(),
                    is_own: false,
                    text: "Записала голосовое с мыслями о том, как лучше сделать таймлайн под видео и подсказки при наведении на вложения в чате.".into(),
                    timestamp: "14:25".into(),
                    attachment: Some(MessageAttachment::VoiceNote {
                        duration_secs: 18,
                        samples: vec![
                            0.25, 0.45, 0.72, 0.50, 0.88, 0.64, 0.35, 0.92, 0.76, 0.44, 0.82, 0.58,
                            0.32, 0.68, 0.52, 0.28, 0.60, 0.42,
                        ],
                    }),
                    reactions: vec![(ReactionKind::Rocket, 2, false), (ReactionKind::Like, 1, false)],
                },
                ChatMessageItem {
                    id: 4,
                    author: "Аня Соколова".into(),
                    is_own: false,
                    text: "Посмотри скриншот сетки — я поправила отступы между колонками и добавила аккуратный контраст для активных элементов.".into(),
                    timestamp: "14:29".into(),
                    attachment: Some(MessageAttachment::File {
                        name: "voxy_layout_preview.png".into(),
                        size_label: "1.2 MB".into(),
                    }),
                    reactions: vec![(ReactionKind::Heart, 3, true), (ReactionKind::Fire, 1, false)],
                },
                ChatMessageItem {
                    id: 5,
                    author: "Аня Соколова".into(),
                    is_own: false,
                    text: "И вот короткая запись того, как выглядит плавный переход между экранами и работа плеера при перемотке по шкале времени.".into(),
                    timestamp: "14:33".into(),
                    attachment: Some(MessageAttachment::File {
                        name: "voxy_ui_demo.mp4".into(),
                        size_label: "14.2 MB".into(),
                    }),
                    reactions: vec![(ReactionKind::Rocket, 3, true), (ReactionKind::Fire, 2, false)],
                },
                ChatMessageItem {
                    id: 6,
                    author: "Избранное".into(),
                    is_own: true,
                    text: "Супер, @anya, всё смотрится цельно. Скину сюда ещё свежий JSON с токенами палитры, чтобы сверить оттенки.".into(),
                    timestamp: "14:36".into(),
                    attachment: Some(MessageAttachment::File {
                        name: "design-tokens.tokens.json".into(),
                        size_label: "20.5 KB".into(),
                    }),
                    reactions: vec![(ReactionKind::Like, 2, true)],
                },
            ],
        );
        messages_by_chat.insert(
            2,
            vec![
                ChatMessageItem {
                    id: 10,
                    author: "Кирилл Петров".into(),
                    is_own: false,
                    text: "Коллеги, тимлид распределил задачи по дизайн-системе: @anya — сетка и карточки, @dmitry — проверка ресайза, @alex_dev — встраивание и перетаскивание вкладок.".into(),
                    timestamp: "11:05".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Fire, 3, true), (ReactionKind::Like, 2, false)],
                },
                ChatMessageItem {
                    id: 11,
                    author: "Кирилл Петров".into(),
                    is_own: false,
                    text: "Обновил файл токенов — поправил оттенки карточек и границ для тёмной темы, загляните перед созвоном.".into(),
                    timestamp: "11:14".into(),
                    attachment: Some(MessageAttachment::File {
                        name: "design-tokens.tokens.json".into(),
                        size_label: "20.5 KB".into(),
                    }),
                    reactions: vec![(ReactionKind::Like, 4, true), (ReactionKind::Rocket, 1, false)],
                },
                ChatMessageItem {
                    id: 12,
                    author: "Аня Соколова".into(),
                    is_own: false,
                    text: "Я уже проверила новые токены на превью макета — зелёный акцент и нейтральные поверхности не конфликтуют.".into(),
                    timestamp: "11:20".into(),
                    attachment: Some(MessageAttachment::File {
                        name: "voxy_layout_preview.png".into(),
                        size_label: "1.2 MB".into(),
                    }),
                    reactions: vec![(ReactionKind::Heart, 3, true)],
                },
                ChatMessageItem {
                    id: 13,
                    author: "Дмитрий Волков".into(),
                    is_own: false,
                    text: "Погонял изменение размеров окна туда-сюда — приложил видео, где видно, что колонки больше не перескакивают рывками.".into(),
                    timestamp: "11:26".into(),
                    attachment: Some(MessageAttachment::File {
                        name: "resize_check.mp4".into(),
                        size_label: "9.6 MB".into(),
                    }),
                    reactions: vec![(ReactionKind::Like, 2, false), (ReactionKind::Fire, 1, false)],
                },
                ChatMessageItem {
                    id: 14,
                    author: "Избранное".into(),
                    is_own: true,
                    text: "Спасибо @dmitry и @kirill! Вечером соберёмся на десять минут и сверим оставшиеся детали по перетаскиванию чатов.".into(),
                    timestamp: "11:31".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Like, 2, true)],
                },
            ],
        );
        messages_by_chat.insert(
            3,
            vec![
                ChatMessageItem {
                    id: 15,
                    author: "Вадим Морозов".into(),
                    is_own: false,
                    text: "Тимлид раздал задачи по аудио- и видеомодулю: @vadim — джиттер-буфер и шумоподавление, @alex_dev — синхронизация состояния звонка и выход из комнаты.".into(),
                    timestamp: "Вчера 19:35".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Fire, 2, true)],
                },
                ChatMessageItem {
                    id: 16,
                    author: "Избранное".into(),
                    is_own: true,
                    text: "Я обновил логику завершения звонка, чтобы при выходе экран звонка и активные индикаторы закрывались полностью. Кидаю черновик роутера кадров.".into(),
                    timestamp: "Вчера 19:52".into(),
                    attachment: Some(MessageAttachment::File {
                        name: "audio_dsp_engine.rs".into(),
                        size_label: "2.4 MB".into(),
                    }),
                    reactions: vec![(ReactionKind::Rocket, 3, true), (ReactionKind::Like, 2, false)],
                },
                ChatMessageItem {
                    id: 17,
                    author: "Вадим Морозов".into(),
                    is_own: false,
                    text: "Протестировал на 48kHz — голос идёт ровно, обводка говорящего срабатывает вовремя, прикладываю запись теста.".into(),
                    timestamp: "Вчера 20:08".into(),
                    attachment: Some(MessageAttachment::File {
                        name: "voice_test_48khz.mp4".into(),
                        size_label: "11.8 MB".into(),
                    }),
                    reactions: vec![(ReactionKind::Like, 2, false)],
                },
                ChatMessageItem {
                    id: 18,
                    author: "Избранное".into(),
                    is_own: true,
                    text: "Отлично @vadim, завтра ещё проверим поведение при пустом голосовом канале и подключении нескольких участников.".into(),
                    timestamp: "Вчера 20:15".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Heart, 1, true)],
                },
            ],
        );
        messages_by_chat.insert(
            4,
            vec![
                ChatMessageItem {
                    id: 20,
                    author: "Макс Ковалёв".into(),
                    is_own: false,
                    text: "Привет @alex_dev! Тимлид попросил меня проверить анимации карточек и реакций, чтобы ничего не мерцало при наведении и клике.".into(),
                    timestamp: "11:55".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Like, 1, false)],
                },
                ChatMessageItem {
                    id: 21,
                    author: "Макс Ковалёв".into(),
                    is_own: false,
                    text: "Набросал схему плавности для карточек — посмотри, пожалуйста, и напиши, если где-то нужно сделать мягче.".into(),
                    timestamp: "12:01".into(),
                    attachment: Some(MessageAttachment::File {
                        name: "card_motion_spec.png".into(),
                        size_label: "840 KB".into(),
                    }),
                    reactions: vec![(ReactionKind::Heart, 2, true), (ReactionKind::Fire, 1, false)],
                },
                ChatMessageItem {
                    id: 22,
                    author: "Избранное".into(),
                    is_own: true,
                    text: "Понял @max, сейчас посмотрю схему и проверю на живых сообщениях с упоминаниями и реакциями.".into(),
                    timestamp: "12:04".into(),
                    attachment: None,
                    reactions: vec![],
                },
            ],
        );

        let mut srv1_msgs = HashMap::new();
        srv1_msgs.insert(
            101,
            vec![
                ChatMessageItem {
                    id: 501,
                    author: "Кирилл Петров".into(),
                    is_own: false,
                    text: "Добро пожаловать на сервер Voxy Core! Здесь обсуждаем общую архитектуру клиента, синхронизацию вкладок и релизные планы.".into(),
                    timestamp: "13:10".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Fire, 3, true), (ReactionKind::Like, 2, false)],
                },
                ChatMessageItem {
                    id: 502,
                    author: "Аня Соколова".into(),
                    is_own: false,
                    text: "Подправила отступы в боковой панели серверов и проверила, что локальные попапы не перекрывают соседние колонки.".into(),
                    timestamp: "13:14".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Heart, 2, false)],
                },
                ChatMessageItem {
                    id: 503,
                    author: "Избранное".into(),
                    is_own: true,
                    text: "Проверил переключение между чатами и вкладками — фокус и черновики теперь держатся отдельно для каждого окна.".into(),
                    timestamp: "13:18".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Like, 2, true)],
                },
                ChatMessageItem {
                    id: 504,
                    author: "Дмитрий Волков".into(),
                    is_own: false,
                    text: "Погонял нагрузочный сценарий с несколькими открытыми чатами и звонком — утечек памяти и подвисаний нет, @alex_dev можно закрывать тикет.".into(),
                    timestamp: "13:24".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Rocket, 2, false)],
                },
            ],
        );
        srv1_msgs.insert(
            102,
            vec![
                ChatMessageItem {
                    id: 511,
                    author: "Аня Соколова".into(),
                    is_own: false,
                    text: "Обновила палитру Espresso и токены дизайн-системы, @alex_dev проверь контраст текста на карточках сообщений.".into(),
                    timestamp: "14:05".into(),
                    attachment: Some(MessageAttachment::File {
                        name: "design-tokens.tokens.json".into(),
                        size_label: "20.5 KB".into(),
                    }),
                    reactions: vec![(ReactionKind::Like, 5, true), (ReactionKind::Heart, 2, false)],
                },
                ChatMessageItem {
                    id: 512,
                    author: "Аня Соколова".into(),
                    is_own: false,
                    text: "Собрала превью адаптивной раскладки для широких и узких окон:".into(),
                    timestamp: "14:12".into(),
                    attachment: Some(MessageAttachment::File {
                        name: "voxy_layout_preview.png".into(),
                        size_label: "1.2 MB".into(),
                    }),
                    reactions: vec![(ReactionKind::Fire, 2, false)],
                },
                ChatMessageItem {
                    id: 513,
                    author: "Избранное".into(),
                    is_own: true,
                    text: "Контрасты отличные, зелёный акцент хорошо читается на тёмном фоне и не сливается со статусами.".into(),
                    timestamp: "14:19".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Like, 1, true)],
                },
                ChatMessageItem {
                    id: 514,
                    author: "Кирилл Петров".into(),
                    is_own: false,
                    text: "Зафиксировали эти токены как базовые для всех модальных окон и карточек участников.".into(),
                    timestamp: "14:25".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Heart, 3, false)],
                },
            ],
        );
        srv1_msgs.insert(
            103,
            vec![
                ChatMessageItem {
                    id: 521,
                    author: "Дмитрий Волков".into(),
                    is_own: false,
                    text: "Собрали кандидат релиза v0.2.4: исправлено мгновенное закрытие вкладки звонка и очистка списка говорящих в голосовом канале.".into(),
                    timestamp: "15:00".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Rocket, 4, true)],
                },
                ChatMessageItem {
                    id: 522,
                    author: "Аня Соколова".into(),
                    is_own: false,
                    text: "Записала короткое видео с проверкой прокрутки, предпросмотра файлов и закрытия карточек по клику вне окна:".into(),
                    timestamp: "15:08".into(),
                    attachment: Some(MessageAttachment::File {
                        name: "voxy_ui_demo.mp4".into(),
                        size_label: "14.2 MB".into(),
                    }),
                    reactions: vec![(ReactionKind::Fire, 3, false)],
                },
                ChatMessageItem {
                    id: 523,
                    author: "Кирилл Петров".into(),
                    is_own: false,
                    text: "Чек-лист по desktop и wasm32 пройден, @kirill и @alex_dev подтверждают готовность к тегу.".into(),
                    timestamp: "15:16".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Like, 3, true)],
                },
            ],
        );

        let mut srv2_msgs = HashMap::new();
        srv2_msgs.insert(
            201,
            vec![
                ChatMessageItem {
                    id: 601,
                    author: "Вадим Морозов".into(),
                    is_own: false,
                    text: "Подключил адаптивный джиттер-буфер для голосовых комнат, теперь при скачках пинга звук не рвётся.".into(),
                    timestamp: "18:40".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Fire, 2, true)],
                },
                ChatMessageItem {
                    id: 602,
                    author: "Вадим Морозов".into(),
                    is_own: false,
                    text: "Выложил актуальную реализацию маршрутизатора аудиофреймов на ревью:".into(),
                    timestamp: "18:45".into(),
                    attachment: Some(MessageAttachment::File {
                        name: "audio_dsp_engine.rs".into(),
                        size_label: "2.4 MB".into(),
                    }),
                    reactions: vec![(ReactionKind::Rocket, 2, false)],
                },
                ChatMessageItem {
                    id: 603,
                    author: "Избранное".into(),
                    is_own: true,
                    text: "Посмотрел роутер — структура чистая, без лишних аллокаций на горячем пути.".into(),
                    timestamp: "18:52".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Like, 2, true)],
                },
            ],
        );
        srv2_msgs.insert(
            202,
            vec![
                ChatMessageItem {
                    id: 611,
                    author: "Дмитрий Волков".into(),
                    is_own: false,
                    text: "Протестировал мультиплексирование потоков QUIC при 5% искусственной потери пакетов — переподключение занимает меньше 40 мс.".into(),
                    timestamp: "19:02".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Like, 3, false)],
                },
                ChatMessageItem {
                    id: 612,
                    author: "Кирилл Петров".into(),
                    is_own: false,
                    text: "Отлично, теперь медиапоток и управляющие события не блокируют друг друга в одном канале.".into(),
                    timestamp: "19:09".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Fire, 2, true)],
                },
                ChatMessageItem {
                    id: 613,
                    author: "Вадим Морозов".into(),
                    is_own: false,
                    text: "Добавил автоматический сброс сессии при выходе из голосового канала, чтобы в списке участников не оставалось фантомов.".into(),
                    timestamp: "19:14".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Heart, 2, false)],
                },
            ],
        );
        srv2_msgs.insert(
            203,
            vec![
                ChatMessageItem {
                    id: 621,
                    author: "Вадим Морозов".into(),
                    is_own: false,
                    text: "Снял профили CPU и памяти на 48 kHz: нагрузка на ядро снизилась с 4.2% до 1.8%.".into(),
                    timestamp: "19:20".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Fire, 3, true)],
                },
                ChatMessageItem {
                    id: 622,
                    author: "Дмитрий Волков".into(),
                    is_own: false,
                    text: "Сверил задержку end-to-end на Windows и Linux — стабильно укладываемся в 22 мс.".into(),
                    timestamp: "19:27".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Rocket, 2, false)],
                },
                ChatMessageItem {
                    id: 623,
                    author: "Избранное".into(),
                    is_own: true,
                    text: "Закрепляем эти значения как целевой бенчмарк перед следующей итерацией.".into(),
                    timestamp: "19:33".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Like, 2, true)],
                },
            ],
        );

        let mut user_notes = HashMap::new();
        user_notes.insert(
            "Аня Соколова".into(),
            "Отвечает за дизайн-систему Espresso и UI-анимации.".into(),
        );
        user_notes.insert(
            "Кирилл Петров".into(),
            "Архитектор транспорта и голосового движка.".into(),
        );

        Self {
            auth: AuthState {
                logged_in: false,
                login_email: "alex.design".into(),
                login_password: "••••••••••••".into(),
                login_error: None,
                totp_code: "482910".into(),
                totp_error: None,
                reg_full_name: "Алексей Смирнов".into(),
                reg_username: "@alex_dev".into(),
                reg_password: "•••••••••".into(),
                reg_accept_terms: true,
                reg_error: None,
                loading_progress: 0.0,
                loading_step: 0,
                loading_status: "Проверка учётной записи...".into(),
            },
            profile: UserProfile {
                full_name: "Алексей Смирнов".into(),
                username: "@alex_dev".into(),
                role: "Lead Designer".into(),
                initials: "АС".into(),
                online: true,
                audio_quality_kbps: 256,
                hw_accel: true,
                notifications_enabled: true,
            },
            selected_chat_id: None,
            next_msg_id: 100,
            messages_by_chat,
            chats: vec![
                ChatPreview {
                    id: 1,
                    title: "Аня Соколова".into(),
                    initials: None,
                    sender_prefix: None,
                    preview_text: "Приложила демо-запись интерфейса".into(),
                    is_typing: false,
                    timestamp: "14:34".into(),
                    online: true,
                    pinned: true,
                    muted: false,
                    unread_count: 2,
                    receipt: ReadReceipt::Sent,
                    category: ChatTab::Personal,
                    is_group: false,
                    description: "Личный диалог".into(),
                    members: vec![],
                },
                ChatPreview {
                    id: 2,
                    title: "Команда дизайна".into(),
                    initials: Some("КД".into()),
                    sender_prefix: Some("Кирилл:".into()),
                    preview_text: "Обновил дизайн-токены и сетку".into(),
                    is_typing: false,
                    timestamp: "11:20".into(),
                    online: true,
                    pinned: true,
                    muted: false,
                    unread_count: 5,
                    receipt: ReadReceipt::None,
                    category: ChatTab::Work,
                    is_group: true,
                    description: "Основной групповой чат команды дизайна и разработки интерфейса VOXY.".into(),
                    members: vec![
                        GroupMember {
                            name: "Алексей Смирнов".into(),
                            username: "@alex_dev".into(),
                            initials: "АС".into(),
                            role: "Владелец".into(),
                            online: true,
                        },
                        GroupMember {
                            name: "Аня Соколова".into(),
                            username: "@anya".into(),
                            initials: "АС".into(),
                            role: "Админ".into(),
                            online: true,
                        },
                        GroupMember {
                            name: "Кирилл Петров".into(),
                            username: "@kirill".into(),
                            initials: "КП".into(),
                            role: "Участник".into(),
                            online: true,
                        },
                        GroupMember {
                            name: "Дмитрий Волков".into(),
                            username: "@dmitry".into(),
                            initials: "ДВ".into(),
                            role: "Участник".into(),
                            online: false,
                        },
                    ],
                },
                ChatPreview {
                    id: 3,
                    title: "engineering-core".into(),
                    initials: Some("#".into()),
                    sender_prefix: None,
                    preview_text: "Вы: Собрали билд 0.2.4, тестируем звук".into(),
                    is_typing: false,
                    timestamp: "Вчера".into(),
                    online: false,
                    pinned: false,
                    muted: true,
                    unread_count: 0,
                    receipt: ReadReceipt::Read,
                    category: ChatTab::Work,
                    is_group: true,
                    description: "Канал релизов, сборки и архитектуры клиента.".into(),
                    members: vec![
                        GroupMember {
                            name: "Алексей Смирнов".into(),
                            username: "@alex_dev".into(),
                            initials: "АС".into(),
                            role: "Админ".into(),
                            online: true,
                        },
                        GroupMember {
                            name: "Вадим Морозов".into(),
                            username: "@vadim".into(),
                            initials: "ВМ".into(),
                            role: "Rust Core".into(),
                            online: false,
                        },
                    ],
                },
                ChatPreview {
                    id: 4,
                    title: "Макс Ковалёв".into(),
                    initials: None,
                    sender_prefix: None,
                    preview_text: "печатает".into(),
                    is_typing: true,
                    timestamp: "12:05".into(),
                    online: true,
                    pinned: false,
                    muted: false,
                    unread_count: 1,
                    receipt: ReadReceipt::None,
                    category: ChatTab::Personal,
                    is_group: false,
                    description: "Личный диалог".into(),
                    members: vec![],
                },
            ],
            contacts: vec![
                ContactItem {
                    id: 1,
                    name: "Алексей Лебедев".into(),
                    username: "@lebedev".into(),
                    initials: "АЛ".into(),
                    role_or_status: "Lead iOS Developer".into(),
                    online: true,
                    favorite: false,
                    linked_chat_id: None,
                },
                ContactItem {
                    id: 2,
                    name: "Аня Соколова".into(),
                    username: "@anya".into(),
                    initials: "АС".into(),
                    role_or_status: "UI/UX Designer".into(),
                    online: true,
                    favorite: true,
                    linked_chat_id: Some(1),
                },
                ContactItem {
                    id: 3,
                    name: "Вадим Морозов".into(),
                    username: "@vadim".into(),
                    initials: "ВМ".into(),
                    role_or_status: "Был(а) недавно".into(),
                    online: false,
                    favorite: true,
                    linked_chat_id: Some(3),
                },
                ContactItem {
                    id: 4,
                    name: "Дмитрий Волков".into(),
                    username: "@dmitry".into(),
                    initials: "ДВ".into(),
                    role_or_status: "DevOps Engineer".into(),
                    online: true,
                    favorite: false,
                    linked_chat_id: None,
                },
                ContactItem {
                    id: 5,
                    name: "Кирилл Петров".into(),
                    username: "@kirill".into(),
                    initials: "КП".into(),
                    role_or_status: "Backend Architect".into(),
                    online: true,
                    favorite: true,
                    linked_chat_id: Some(2),
                },
            ],
            search_context: SearchContext::ChatList,
            search_selected_chat_ids: HashSet::new(),
            search_query: String::new(),
            popup_context_rect: None,
            green_outline_chat_id: None,
            local_search_chat_id: None,
            local_search_query: String::new(),
            local_file_chat_id: None,
            active_dialog_rect: None,
            embedded_rects: std::collections::HashMap::new(),
            pane_contexts: std::collections::HashMap::new(),
            active_surface_key: None,
            joined_voice_channel_id: None,
            notifications: vec![
                NotificationItem {
                    id: 1,
                    initials: "КП".into(),
                    is_system: false,
                    title: "Кирилл Петров".into(),
                    body: "Упомянул ".into(),
                    mention_user: Some("@alex_dev".into()),
                    chat_tag: Some("#Команда дизайна".into()),
                    chat_id: Some(2),
                    time_ago: "5м".into(),
                    unread: true,
                },
                NotificationItem {
                    id: 2,
                    initials: "АС".into(),
                    is_system: false,
                    title: "Аня Соколова".into(),
                    body: "Написала ".into(),
                    mention_user: Some("@anya".into()),
                    chat_tag: Some("#Аня Соколова".into()),
                    chat_id: Some(1),
                    time_ago: "14м".into(),
                    unread: true,
                },
                NotificationItem {
                    id: 3,
                    initials: "SYS".into(),
                    is_system: true,
                    title: "Системное обновление".into(),
                    body: "Успешно загружен профиль звука 48kHz".into(),
                    mention_user: None,
                    chat_tag: None,
                    chat_id: None,
                    time_ago: "1ч".into(),
                    unread: false,
                },
            ],
            next_notif_id: 10,
            upload_queue: vec![
                UploadQueueItem {
                    id: 1,
                    badge: "RS".into(),
                    name: "audio_dsp_engine.rs".into(),
                    size_label: "2.4 MB".into(),
                    state: TransferState::InProgress,
                },
                UploadQueueItem {
                    id: 2,
                    badge: "JSON".into(),
                    name: "design-tokens.tokens.json".into(),
                    size_label: "20.5 KB".into(),
                    state: TransferState::Completed,
                },
            ],
            media_gallery: vec![
                MediaGalleryItem {
                    id: 1,
                    name: "voxy_layout_preview.png".into(),
                    size_label: "1.2 MB".into(),
                    selected: true,
                    failed: false,
                },
                MediaGalleryItem {
                    id: 2,
                    name: "voxy_ui_demo.mp4".into(),
                    size_label: "14.2 MB".into(),
                    selected: false,
                    failed: false,
                },
                MediaGalleryItem {
                    id: 3,
                    name: "voice_spectrum.svg".into(),
                    size_label: "320 KB".into(),
                    selected: false,
                    failed: false,
                },
            ],
            next_upload_id: 10,
            voice_channels: vec!["General".into(), "Gaming".into(), "Music".into()],
            selected_voice_channel: "General".into(),
            voice_participants: vec![
                VoiceParticipant {
                    name: "Аня Соколова".into(),
                    volume: 0.85,
                },
                VoiceParticipant {
                    name: "Кирилл Петров".into(),
                    volume: 0.90,
                },
                VoiceParticipant {
                    name: "Дмитрий Волков".into(),
                    volume: 0.70,
                },
            ],


            servers: vec![
                ServerItem {
                    id: 1,
                    name: "Voxy Core".into(),
                    badge: "VC".into(),
                    members_online: 18,
                    channels: vec![
                        ServerChannel {
                            id: 101,
                            name: "general".into(),
                            kind: ServerChannelKind::Text,
                            unread: 2,
                            active_users: vec![],
                        },
                        ServerChannel {
                            id: 102,
                            name: "design-system".into(),
                            kind: ServerChannelKind::Text,
                            unread: 0,
                            active_users: vec![],
                        },
                        ServerChannel {
                            id: 103,
                            name: "releases".into(),
                            kind: ServerChannelKind::Text,
                            unread: 0,
                            active_users: vec![],
                        },
                        ServerChannel {
                            id: 104,
                            name: "Lounge Voice".into(),
                            kind: ServerChannelKind::Voice,
                            unread: 0,
                            active_users: vec![
                                "Аня Соколова".into(),
                                "Кирилл Петров".into(),
                                "Дмитрий Волков".into(),
                            ],
                        },
                        ServerChannel {
                            id: 105,
                            name: "Empty Room".into(),
                            kind: ServerChannelKind::Voice,
                            unread: 0,
                            active_users: vec![],
                        },
                    ],
                    messages_by_channel: srv1_msgs,
                },
                ServerItem {
                    id: 2,
                    name: "Rust & Audio".into(),
                    badge: "RA".into(),
                    members_online: 9,
                    channels: vec![
                        ServerChannel {
                            id: 201,
                            name: "dsp-discussion".into(),
                            kind: ServerChannelKind::Text,
                            unread: 1,
                            active_users: vec![],
                        },
                        ServerChannel {
                            id: 202,
                            name: "quic-net".into(),
                            kind: ServerChannelKind::Text,
                            unread: 0,
                            active_users: vec![],
                        },
                        ServerChannel {
                            id: 203,
                            name: "benchmarks".into(),
                            kind: ServerChannelKind::Text,
                            unread: 0,
                            active_users: vec![],
                        },
                        ServerChannel {
                            id: 204,
                            name: "Stage Room".into(),
                            kind: ServerChannelKind::Voice,
                            unread: 0,
                            active_users: vec![
                                "Вадим Морозов".into(),
                                "Дмитрий Волков".into(),
                            ],
                        },
                        ServerChannel {
                            id: 205,
                            name: "Silent Room".into(),
                            kind: ServerChannelKind::Voice,
                            unread: 0,
                            active_users: vec![],
                        },
                    ],
                    messages_by_channel: srv2_msgs,
                },
            ],
            selected_server_id: None,
            server_list_collapsed: false,
            selected_server_channel_id: None,
            chat_drafts: std::collections::HashMap::new(),
            chat_staged_files: std::collections::HashMap::new(),
            server_drafts: std::collections::HashMap::new(),
            channel_staged_files: std::collections::HashMap::new(),
            call: ActiveCallState::default(),
            inspected_user: None,
            inspect_seq: 0,
            user_notes,
            file_preview: None,
            group_profile_overlay_chat_id: None,
        }
    }
}

impl DataManager {
    pub fn try_login(&mut self) -> bool {
        if self.auth.login_email.trim().is_empty() {
            self.auth.login_error = Some("Введите email или имя пользователя".into());
            return false;
        }
        if self.auth.login_password.is_empty() {
            self.auth.login_error = Some("Введите пароль".into());
            return false;
        }
        self.auth.login_error = None;
        self.auth.totp_error = None;
        true
    }

    pub fn try_verify_totp(&mut self) -> bool {
        let digits: String = self.auth.totp_code.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() < 6 {
            self.auth.totp_error = Some("Введите 6-значный код TOTP".into());
            return false;
        }
        self.auth.totp_error = None;
        self.auth.loading_progress = 0.0;
        self.auth.loading_step = 0;
        self.auth.loading_status = "Проверка учётной записи...".into();
        true
    }

    pub fn try_register(&mut self) -> bool {
        if self.auth.reg_full_name.trim().is_empty() {
            self.auth.reg_error = Some("Укажите имя и фамилию".into());
            return false;
        }
        if self.auth.reg_username.trim().is_empty() {
            self.auth.reg_error = Some("Укажите username".into());
            return false;
        }
        if !self.auth.reg_accept_terms {
            self.auth.reg_error = Some("Необходимо принять условия сервиса".into());
            return false;
        }
        self.auth.reg_error = None;
        self.profile.full_name = self.auth.reg_full_name.trim().to_string();
        let uname = self.auth.reg_username.trim();
        self.profile.username = if uname.starts_with('@') {
            uname.to_string()
        } else {
            format!("@{uname}")
        };
        self.profile.initials = self
            .profile
            .full_name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        self.auth.loading_progress = 0.0;
        self.auth.loading_step = 0;
        self.auth.loading_status = "Создание профиля...".into();
        true
    }

    pub fn logout(&mut self) {
        self.auth.logged_in = false;
        self.call.active = false;
        self.joined_voice_channel_id = None;
        self.file_preview = None;
        self.inspected_user = None;
        self.group_profile_overlay_chat_id = None;
    }

    pub fn push_mention_notifications(&mut self, chat_id: u64, author: &str, text: &str) {
        let chat_title = self
            .chats
            .iter()
            .find(|c| c.id == chat_id)
            .map(|c| c.title.clone())
            .unwrap_or_else(|| "Чат".into());

        let mentions: Vec<String> = text
            .split_whitespace()
            .filter(|w| w.starts_with('@') && w.len() > 1)
            .map(|w| {
                w.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '@')
                    .to_string()
            })
            .collect();

        for mention in mentions {
            let id = self.next_notif_id;
            self.next_notif_id += 1;
            let initials: String = author
                .split_whitespace()
                .filter_map(|w| w.chars().next())
                .take(2)
                .collect::<String>()
                .to_uppercase();
            self.notifications.insert(
                0,
                NotificationItem {
                    id,
                    initials: if initials.is_empty() {
                        "U".into()
                    } else {
                        initials
                    },
                    is_system: false,
                    title: author.to_string(),
                    body: "Упомянул ".into(),
                    mention_user: Some(mention),
                    chat_tag: Some(format!("#{chat_title}")),
                    chat_id: Some(chat_id),
                    time_ago: "сейчас".into(),
                    unread: true,
                },
            );
        }
    }

    pub fn start_call_internal(
        &mut self,
        chat_id: u64,
        title: String,
        is_server_call: bool,
        overlay_over_chat: bool,
        participants: Vec<String>,
        now_secs: f64,
    ) {
        let initials: String = title
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        self.call.active = true;
        self.call.is_server_call = is_server_call;
        self.call.overlay_over_chat = overlay_over_chat;
        self.call.chat_id = chat_id;
        self.call.peer_name = title;
        self.call.peer_initials = if initials.is_empty() {
            "U".into()
        } else {
            initials
        };
        self.call.participants = participants;
        self.call.started_at = now_secs;
        self.call.mic_muted = false;
    }

    pub fn start_call(&mut self, chat_id: u64, title: String, now_secs: f64) {
        let parts = vec![
            title.clone(),
            "Вы".into(),
        ];
        self.start_call_internal(chat_id, title, false, true, parts, now_secs);
    }

    pub fn start_server_call(&mut self, channel_id: u64, title: String, now_secs: f64) {
        for s in &mut self.servers {
            for c in &mut s.channels {
                if c.id == channel_id && !c.active_users.iter().any(|u| u == "Вы") {
                    c.active_users.push("Вы".into());
                }
            }
        }
        let mut parts: Vec<String> = self
            .servers
            .iter()
            .flat_map(|s| s.channels.iter())
            .find(|c| c.id == channel_id)
            .map(|c| c.active_users.clone())
            .unwrap_or_default();
        if !parts.iter().any(|u| u == "Вы") {
            parts.push("Вы".into());
        }
        self.start_call_internal(channel_id, title, true, false, parts, now_secs);
    }

    pub fn end_call(&mut self) {
        self.call.active = false;
        self.call.cam_setup_open = false;
        self.call.participants.clear();
        self.joined_voice_channel_id = None;
        for s in &mut self.servers {
            for c in &mut s.channels {
                c.active_users.retain(|u| u != "Вы" && u != "Избранное");
            }
        }
    }

    pub fn current_speaker_name(&self, now_secs: f64) -> Option<String> {
        if !self.call.active || self.call.participants.is_empty() {
            return None;
        }
        let idx = ((now_secs / 2.6) as usize) % self.call.participants.len();
        self.call.participants.get(idx).cloned()
    }

    pub fn inspect_user_by_handle_or_name(&mut self, handle_or_name: &str) {
        self.inspect_user_at(handle_or_name, None);
    }

    pub fn inspect_user_at(&mut self, handle_or_name: &str, anchor: Option<[f32; 2]>) {
        let clean = handle_or_name.trim().trim_start_matches('@').to_lowercase();
        let is_self_user = clean == "me"
            || clean == self.profile.username.trim().trim_start_matches('@').to_lowercase()
            || clean == self.profile.full_name.to_lowercase();
        let contact = self.contacts.iter().find(|c| {
            c.name.to_lowercase() == clean
                || c.username.trim_start_matches('@').to_lowercase() == clean
        });
        let display_name = if is_self_user {
            "Избранное".into()
        } else {
            contact
                .map(|c| c.name.clone())
                .unwrap_or_else(|| handle_or_name.to_string())
        };
        let initials = if is_self_user {
            "ИЗ".into()
        } else {
            contact
                .map(|c| c.initials.clone())
                .unwrap_or_else(|| {
                    display_name
                        .split_whitespace()
                        .filter_map(|w| w.chars().next())
                        .take(2)
                        .collect::<String>()
                        .to_uppercase()
                })
        };
        let username = contact
            .map(|c| c.username.clone())
            .unwrap_or_else(|| format!("@{clean}"));
        let role = if is_self_user {
            self.profile.role.clone()
        } else {
            contact
                .map(|c| c.role_or_status.clone())
                .unwrap_or_else(|| "Участник".into())
        };
        let linked_chat_id = contact.and_then(|c| c.linked_chat_id);
        let volume = self
            .voice_participants
            .iter()
            .find(|p| p.name == display_name)
            .map(|p| p.volume)
            .unwrap_or(0.85);

        self.inspect_seq = self.inspect_seq.wrapping_add(1);
        self.inspected_user = Some(InspectedUserPopup {
            name: display_name,
            username,
            initials,
            role,
            status_text: "В сети".into(),
            volume,
            muted_locally: false,
            detailed_open: false,
            linked_chat_id,
            anchor_pos: anchor,
        });
    }

    pub fn open_or_create_chat_for_user(&mut self, name: &str) -> u64 {
        let trimmed = name.trim();
        let low = trimmed.trim_start_matches('@').to_lowercase();
        let self_handle = self
            .profile
            .username
            .trim()
            .trim_start_matches('@')
            .to_lowercase();
        let is_self = low == "me"
            || low == "вы"
            || low == "избранное"
            || low == self_handle
            || trimmed.eq_ignore_ascii_case(&self.profile.full_name);

        if is_self {
            if let Some(ch) = self.chats.iter().find(|c| !c.is_group && c.title == "Избранное") {
                self.selected_chat_id = Some(ch.id);
                return ch.id;
            }
            let fav_id = self.chats.iter().map(|c| c.id).max().unwrap_or(0) + 1;
            self.chats.push(ChatPreview {
                id: fav_id,
                title: "Избранное".into(),
                initials: Some("ИЗ".into()),
                sender_prefix: None,
                preview_text: "Личные заметки, черновики и важные ссылки".into(),
                is_typing: false,
                timestamp: "Сейчас".into(),
                online: true,
                pinned: true,
                muted: false,
                unread_count: 0,
                receipt: ReadReceipt::Read,
                category: ChatTab::Personal,
                is_group: false,
                description: "Избранные заметки и черновики".into(),
                members: vec![GroupMember {
                    name: "Избранное".into(),
                    username: self.profile.username.clone(),
                    initials: "ИЗ".into(),
                    role: "Личные заметки".into(),
                    online: true,
                }],
            });
            self.messages_by_chat.entry(fav_id).or_insert_with(|| {
                vec![ChatMessageItem {
                    id: self.next_msg_id,
                    author: "Избранное".into(),
                    is_own: true,
                    text: "Здесь удобно хранить личные заметки, черновики сообщений и ссылки на нужные файлы, чтобы быстро вернуться к ним во время работы.".into(),
                    timestamp: "Сегодня".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Heart, 1, true)],
                }]
            });
            self.next_msg_id += 1;
            self.selected_chat_id = Some(fav_id);
            return fav_id;
        }

        if let Some(ch) = self
            .chats
            .iter()
            .find(|c| !c.is_group && c.title.eq_ignore_ascii_case(trimmed))
        {
            self.selected_chat_id = Some(ch.id);
            return ch.id;
        }

        let new_id = self.chats.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        let initials = trimmed
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        let init_str = if initials.is_empty() {
            "ЧТ".to_string()
        } else {
            initials
        };
        self.chats.push(ChatPreview {
            id: new_id,
            title: trimmed.to_string(),
            initials: Some(init_str.clone()),
            sender_prefix: None,
            preview_text: "Новый личный диалог".into(),
            is_typing: false,
            timestamp: "Сейчас".into(),
            online: true,
            pinned: false,
            muted: false,
            unread_count: 0,
            receipt: ReadReceipt::Read,
            category: ChatTab::Personal,
            is_group: false,
            description: format!("Личный чат с {trimmed}"),
            members: vec![
                GroupMember {
                    name: trimmed.to_string(),
                    username: format!(
                        "@{}",
                        trimmed.split_whitespace().next().unwrap_or("user").to_lowercase()
                    ),
                    initials: init_str,
                    role: "Участник".into(),
                    online: true,
                },
                GroupMember {
                    name: "Избранное".into(),
                    username: self.profile.username.clone(),
                    initials: "ИЗ".into(),
                    role: "Участник".into(),
                    online: true,
                },
            ],
        });
        self.messages_by_chat.entry(new_id).or_default();
        self.selected_chat_id = Some(new_id);
        new_id
    }



    pub fn selected_server_index(&self) -> Option<usize> {
        let sid = self.selected_server_id?;
        self.servers.iter().position(|s| s.id == sid)
    }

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
            r = egui::Rect::from_min_max(egui::Pos2::new(min_x, min_y), egui::Pos2::new(max_x, max_y));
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
