use indexmap::IndexMap;
use rustc_hash::FxHashMap;
use std::collections::HashSet;
use std::sync::Arc;

use lib_protocol::identifiers::{IdUuid, MessageId, Uuid};
use lib_utils::time::{SystemTime, UNIX_EPOCH};

use crate::voxy_ui::components::TransferState;
use crate::voxy_ui::components::icons::VoxyIcon;
use crate::voxy_ui::messages::{
    HeightCache, Master, MessageWindow, ScrollTracker, WindowView, extend_reveal, initial_reveal,
};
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

    pub fn emoji(self) -> &'static str {
        match self {
            ReactionKind::Like => "👍",
            ReactionKind::Heart => "❤️",
            ReactionKind::Fire => "🔥",
            ReactionKind::Laugh => "😂",
            ReactionKind::Rocket => "🚀",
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

// ---------------------------------------------------------------------------
// Оконная лента сообщений. Логика окон, высот и компенсации прокрутки — в
// `voxy_ui::messages` (чистый код с тестами); здесь — владение данными и рассылка
// уведомлений тем панелям, которые держат нужное окно.
// ---------------------------------------------------------------------------

/// Беседа с лентой сообщений.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum ConvKey {
    Chat(u64),
    Channel { server_idx: usize, channel_id: u64 },
}

/// Вью ленты: беседа + контекст панели (один чат может быть открыт в нескольких панелях).
pub type ViewKey = (ConvKey, u64);

type MessageMaster = Master<MessageId, ChatMessageItem>;

// Мок "сервера": у некоторых бесед длинная история, которая подгружается страницами.
const MOCK_HISTORY_TOTAL: usize = 3000;
const MOCK_FIRST_PAGE: usize = 40;
const MOCK_OLDER_PAGE: usize = 40;
const MOCK_LATENCY_SECS: f64 = 0.25;
const MOCK_ID_BASE: u128 = 1_000_000;

/// Сколько истории ещё "лежит на сервере" и идёт ли её загрузка.
#[derive(Clone, Copy, Debug)]
struct MockHistory {
    seeded: bool,
    remaining: usize,
    ready_at: Option<f64>,
}

impl MockHistory {
    fn new() -> Self {
        Self {
            seeded: false,
            remaining: MOCK_HISTORY_TOTAL,
            ready_at: None,
        }
    }
}

/// Состояние одной панели ленты. Живёт, пока панель рисуется; перестала рисоваться —
/// удаляется (`prune_message_views`), и менеджер больше её не уведомляет.
pub struct MessageView {
    conv: ConvKey,
    view: WindowView<ChatMessageItem>,
    heights: HeightCache<MessageId>,
    tracker: ScrollTracker<MessageId>,
    /// Первое видимое сообщение прошлого кадра — по нему выбираются окна.
    anchor: Option<MessageId>,
    scroll_to: Option<f32>,
    /// Последнее видимое сообщение прошлого кадра — по нему решается, пора ли показать
    /// следующую порцию (см. [`extend_reveal`]).
    last_visible: Option<MessageId>,
    /// Показанный пользователю диапазон `[first, last]` (по id, чтобы переживать подгрузку
    /// истории). Только он формирует длину полосы прокрутки; prefetch-окна в неё не входят.
    revealed: Option<(MessageId, MessageId)>,
    content_width: f32,
    /// Смещение прокрутки, с которым egui начнёт следующий кадр.
    offset_eff: Option<f32>,
    /// Модельная координата якоря (по кэшу высот, от начала показанного диапазона) на конец
    /// прошлого кадра: по её изменению
    /// до отрисовки видно, насколько сдвинулся контент над якорем (пришла история и т.п.).
    anchor_model_y: Option<(MessageId, f32)>,
    /// Сдвиг, скомпенсированный в начале текущего кадра.
    applied_shift: f32,
    /// Переиспользуемый буфер отчёта кадра (чтобы не аллоцировать каждый кадр).
    positions: Vec<(MessageId, f32, f32)>,
    last_frame: u64,
}

impl MessageView {
    fn new(conv: ConvKey) -> Self {
        Self {
            conv,
            view: WindowView::new(),
            heights: HeightCache::default(),
            tracker: ScrollTracker::default(),
            anchor: None,
            scroll_to: None,
            last_visible: None,
            revealed: None,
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
    /// pre → current → post (`None` — такого окна нет). Окна загружены заранее, но рисуется
    /// только их пересечение с [`ViewFrame::reveal`] (см. [`ViewFrame::messages`]).
    pub windows: [Option<Arc<MessageWindow<ChatMessageItem>>>; 3],
    /// Показанный пользователю диапазон `[start, end)` индексов мастера.
    pub reveal: (usize, usize),
    /// Высота показанных, но выгруженных из окон сообщений над окнами (по измеренным высотам).
    pub above_px: f32,
    /// То же под окнами.
    pub below_px: f32,
    /// Явное смещение прокрутки (компенсация сдвига контента).
    pub scroll_to: Option<f32>,
    /// В беседе ещё нет сообщений.
    pub is_empty: bool,
    /// Идёт подгрузка более старых сообщений.
    pub loading_older: bool,
    /// Пустой буфер для отчёта кадра: `(id, top, bottom)` в координатах контента.
    pub positions: Vec<(MessageId, f32, f32)>,
    /// Ширина содержимого ленты на прошлом кадре (0 — ещё неизвестна). Нужна, чтобы
    /// измерить новые сообщения с той же шириной переноса строк, что и при отрисовке.
    pub content_width: f32,
    /// Невязка компенсации с прошлого кадра (без предсказанного сдвига).
    residual_scroll: Option<f32>,
}

impl ViewFrame {
    /// Сообщения, которые надо нарисовать: загруженные окнами И уже показанные пользователю.
    /// Подготовленные заранее (prefetch), но ещё не показанные окна в ленту не попадают —
    /// иначе полоса прокрутки вытянулась бы раньше, чем пользователь до них дошёл.
    pub fn messages(&self) -> impl Iterator<Item = &Arc<ChatMessageItem>> {
        let (from, to) = self.reveal;
        self.windows
            .iter()
            .flatten()
            .flat_map(|w| w.iter_indexed())
            .filter(move |(idx, _)| (from..to).contains(idx))
            .map(|(_, item)| item)
    }
}

/// Отчёт об отрисованном кадре для [`DataManager::end_message_view`].
pub struct ViewReport {
    pub positions: Vec<(MessageId, f32, f32)>,
    pub offset: f32,
    pub viewport_h: f32,
    pub content_h: f32,
    /// Ширина содержимого ленты (внутри `ScrollArea`).
    pub content_w: f32,
}

/// Индексы показанного диапазона `[start, end)` по сохранённым id.
fn reveal_range(
    revealed: Option<(MessageId, MessageId)>,
    master: &MessageMaster,
) -> Option<(usize, usize)> {
    let (first, last) = revealed?;
    Some((
        master.get_index_of(&first)?,
        master.get_index_of(&last)? + 1,
    ))
}

/// Id краёв диапазона `[start, end)` (`None` для пустого).
fn reveal_ids(range: (usize, usize), master: &MessageMaster) -> Option<(MessageId, MessageId)> {
    if range.0 >= range.1 {
        return None;
    }
    Some((
        *master.get_index(range.0)?.0,
        *master.get_index(range.1 - 1)?.0,
    ))
}

fn master_ref<'a>(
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

fn master_mut<'a>(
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
fn next_message_id(master: &MessageMaster) -> MessageId {
    let last = master
        .last()
        .map(|(id, _)| id.as_uuid().as_u128())
        .unwrap_or(MOCK_ID_BASE);
    MessageId::from_u128(last + 1)
}

fn mock_message_id(n: usize) -> MessageId {
    MessageId::from_u128(MOCK_ID_BASE + 1 + n as u128)
}

/// Случайное сообщение для мок-истории.
fn mock_message(rng: &mut SimpleRng, id: MessageId, is_channel: bool) -> ChatMessageItem {
    const CHAT_AUTHORS: [&str; 6] = [
        "Аня Соколова",
        "Избранное",
        "Кирилл Петров",
        "Дмитрий Волков",
        "Вадим Морозов",
        "Макс Ковалёв",
    ];
    const CHANNEL_AUTHORS: [&str; 5] = [
        "Кирилл Петров",
        "Аня Соколова",
        "Дмитрий Волков",
        "Вадим Морозов",
        "Избранное",
    ];
    let (authors, own_idx): (&[&str], usize) = if is_channel {
        (&CHANNEL_AUTHORS, 4)
    } else {
        (&CHAT_AUTHORS, 1)
    };
    let author_idx = rng.range(0, authors.len());
    let hour = 9 + rng.range(0, 14);
    let minute = rng.range(0, 60);
    let text = rng.random_text();
    let (attachment, reactions) = if is_channel {
        (None, Vec::new())
    } else {
        let attachment = if rng.range(0, 10) < 2 {
            Some(MessageAttachment::File {
                name: format!("file_{}.bin", rng.range(0, 500)),
                size_label: format!("{} KB", rng.range(1, 500)),
            })
        } else if rng.range(0, 15) < 1 {
            Some(MessageAttachment::VoiceNote {
                duration_secs: rng.range(5, 61) as u32,
                samples: vec![0.2, 0.5, 0.7],
            })
        } else {
            None
        };
        let reactions = if rng.range(0, 5) == 0 {
            vec![(ReactionKind::Like, rng.range(1, 6) as u32, true)]
        } else {
            Vec::new()
        };
        (attachment, reactions)
    };
    ChatMessageItem {
        id,
        author: authors[author_idx].into(),
        is_own: author_idx == own_idx,
        text,
        timestamp: format!("{hour:02}:{minute:02}"),
        attachment,
        reactions,
    }
}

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

/// Simple xorshift PRNG for deterministic-ish random message generation.
/// Seeded from system time; no external dependency required.
pub struct SimpleRng {
    state: u64,
}

impl SimpleRng {
    pub fn new() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0xDEAD_BEEF_CAFE_BABE);
        Self {
            state: seed.wrapping_mul(0x9E3779B97F4A7C15),
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    pub fn range(&mut self, min: usize, max: usize) -> usize {
        if min >= max {
            return min;
        }
        let span = max - min;
        min + ((self.next_u64() as usize) % span)
    }

    pub fn word(&mut self) -> String {
        let len = self.range(4, 21);
        // Mix of Cyrillic and Latin to look like chat noise
        let consonants = [
            "б", "в", "г", "д", "ж", "з", "к", "л", "м", "н", "п", "р", "с", "т", "ф", "х", "ц",
            "ч", "ш", "щ", "b", "c", "d", "f", "g", "h", "k", "l", "m", "n", "p", "r", "s", "t",
            "v", "w", "x", "z",
        ];
        let vowels = [
            "а", "е", "ё", "и", "о", "у", "ы", "э", "ю", "я", "a", "e", "i", "o", "u", "y",
        ];
        let mut s = String::with_capacity(len);
        for i in 0..len {
            if i % 2 == 0 {
                s.push_str(consonants[self.range(0, consonants.len())]);
            } else {
                s.push_str(vowels[self.range(0, vowels.len())]);
            }
        }
        s
    }

    pub fn random_text(&mut self) -> String {
        let word_count = self.range(3, 101);
        let mut words: Vec<String> = Vec::with_capacity(word_count);
        for _ in 0..word_count {
            words.push(self.word());
        }
        words.join(" ")
    }
}

impl Default for SimpleRng {
    fn default() -> Self {
        Self::new()
    }
}

pub struct DataManager {
    pub auth: AuthState,
    pub profile: UserProfile,
    pub chats: Vec<ChatPreview>,
    pub messages_by_chat: FxHashMap<u64, IndexMap<MessageId, Arc<ChatMessageItem>>>,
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
    pub embedded_rects: FxHashMap<String, [f32; 4]>,
    pub pane_contexts: FxHashMap<String, PaneContextState>,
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
    pub chat_drafts: FxHashMap<u64, String>,
    pub chat_staged_files: FxHashMap<u64, Vec<(String, String)>>,
    pub server_drafts: FxHashMap<u64, String>,
    pub channel_staged_files: FxHashMap<u64, Vec<(String, String)>>,
    pub call: ActiveCallState,
    pub inspected_user: Option<InspectedUserPopup>,
    pub inspect_seq: u64,
    pub user_notes: FxHashMap<String, String>,
    pub file_preview: Option<FilePreviewState>,
    pub group_profile_overlay_chat_id: Option<u64>,
    /// Панели ленты, которые сейчас рисуются (см. [`MessageView`]).
    message_views: FxHashMap<ViewKey, MessageView>,
    /// Мок "сервера": сколько истории ещё не загружено.
    history: FxHashMap<ConvKey, MockHistory>,
}

impl Default for DataManager {
    fn default() -> Self {
        let messages_by_chat: FxHashMap<u64, IndexMap<MessageId, Arc<ChatMessageItem>>> =
            FxHashMap::default();
        let srv1_msgs: FxHashMap<u64, IndexMap<MessageId, Arc<ChatMessageItem>>> =
            FxHashMap::default();
        let srv2_msgs: FxHashMap<u64, IndexMap<MessageId, Arc<ChatMessageItem>>> =
            FxHashMap::default();
        // Мок "сервера": у этих бесед длинная история, она подгружается страницами.
        let mut history = FxHashMap::default();
        for id in [1, 2, 3, 4] {
            history.insert(ConvKey::Chat(id), MockHistory::new());
        }
        for (server_idx, ids) in [(0, [101, 102, 103]), (1, [201, 202, 203])] {
            for channel_id in ids {
                history.insert(
                    ConvKey::Channel {
                        server_idx,
                        channel_id,
                    },
                    MockHistory::new(),
                );
            }
        }
        let mut user_notes = FxHashMap::default();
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
                    description:
                        "Основной групповой чат команды дизайна и разработки интерфейса VOXY."
                            .into(),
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
            embedded_rects: FxHashMap::default(),
            pane_contexts: FxHashMap::default(),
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
                            active_users: vec!["Вадим Морозов".into(), "Дмитрий Волков".into()],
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
            chat_drafts: FxHashMap::default(),
            chat_staged_files: FxHashMap::default(),
            server_drafts: FxHashMap::default(),
            channel_staged_files: FxHashMap::default(),
            call: ActiveCallState::default(),
            inspected_user: None,
            inspect_seq: 0,
            user_notes,
            file_preview: None,
            group_profile_overlay_chat_id: None,
            message_views: FxHashMap::default(),
            history,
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
        let digits: String = self
            .auth
            .totp_code
            .chars()
            .filter(|c| c.is_ascii_digit())
            .collect();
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
        self.message_views.clear();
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
        let parts = vec![title.clone(), "Вы".into()];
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
            || clean
                == self
                    .profile
                    .username
                    .trim()
                    .trim_start_matches('@')
                    .to_lowercase()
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
            contact.map(|c| c.initials.clone()).unwrap_or_else(|| {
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
            if let Some(ch) = self
                .chats
                .iter()
                .find(|c| !c.is_group && c.title == "Избранное")
            {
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
                let mut map = IndexMap::new();
                let msg_id = MessageId::from_u128(self.next_msg_id as u128);
                map.insert(msg_id, Arc::new(ChatMessageItem {
                    id: msg_id,
                    author: "Избранное".into(),
                    is_own: true,
                    text: "Здесь удобно хранить личные заметки, черновики сообщений и ссылки на нужные файлы, чтобы быстро вернуться к ним во время работы.".into(),
                    timestamp: "Сегодня".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Heart, 1, true)],
                }));
                map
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
                        trimmed
                            .split_whitespace()
                            .next()
                            .unwrap_or("user")
                            .to_lowercase()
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

    // ------------------------------------------------------------------
    // Оконная лента сообщений
    // ------------------------------------------------------------------

    /// Начало кадра ленты: подтягивает пришедшую историю, сдвигает окна под позицию
    /// пользователя, решает, не пора ли показать следующую порцию уже загруженных
    /// сообщений, считает спейсеры вокруг окон и, если нужно, просит у "сервера" более
    /// старые сообщения. `frame` — номер кадра egui, `now` — время в секундах,
    /// `width` — ширина ленты (высоты сообщений зависят от неё).
    ///
    /// Если в окнах есть ещё не измеренные сообщения, их стоит измерить до отрисовки и
    /// вызвать [`DataManager::record_heights`] и [`DataManager::refresh_message_view`] —
    /// тогда спейсеры и компенсация прокрутки будут точными и лента не прыгнет.
    pub fn begin_message_view(
        &mut self,
        key: ViewKey,
        frame: u64,
        now: f64,
        width: f32,
    ) -> ViewFrame {
        let conv = key.0;
        self.poll_history(now);
        self.prune_message_views(frame);
        self.seed_mock_history(conv);

        let loading_older = self
            .history
            .get(&conv)
            .is_some_and(|h| h.ready_at.is_some());
        let empty = MessageMaster::default();
        let master = master_ref(&self.messages_by_chat, &self.servers, conv).unwrap_or(&empty);
        let len = master.len();

        let view = self
            .message_views
            .entry(key)
            .or_insert_with(|| MessageView::new(conv));
        view.last_frame = frame;
        view.heights.set_width(width);

        // Без якоря (вью только открыта) стоим на самом новом сообщении.
        let anchor_idx = view
            .anchor
            .and_then(|id| master.get_index_of(&id))
            .unwrap_or(len.saturating_sub(1));
        let last_idx = view
            .last_visible
            .and_then(|id| master.get_index_of(&id))
            .unwrap_or(anchor_idx);
        view.view.sync(master, anchor_idx);

        // Что показано пользователю: сначала только последняя порция; дальше диапазон растёт,
        // когда пользователь подходит к его границе (подготовленные окна уже в памяти).
        let held = view.view.span().unwrap_or((len, len));
        let reveal = match reveal_range(view.revealed, master) {
            Some(range) => extend_reveal(range, anchor_idx, last_idx, held),
            None => initial_reveal(len),
        };
        view.revealed = reveal_ids(reveal, master);

        let mut out = ViewFrame {
            windows: view.view.windows().clone(),
            reveal,
            above_px: 0.0,
            below_px: 0.0,
            scroll_to: None,
            is_empty: len == 0,
            loading_older,
            positions: std::mem::take(&mut view.positions),
            content_width: view.content_width,
            residual_scroll: view.scroll_to.take(),
        };
        self.layout_message_view(key, &mut out);

        // Держим самое старое загруженное окно — пора запрашивать историю заранее.
        let holds_oldest = out
            .windows
            .iter()
            .flatten()
            .next()
            .is_some_and(|w| w.start_idx() == 0);
        if holds_oldest && !out.is_empty {
            self.request_older(conv, now);
        }
        out
    }

    /// Есть ли у сообщения измеренная высота (для данной вью и ширины ленты).
    pub fn is_height_known(&self, key: ViewKey, id: MessageId) -> bool {
        self.message_views
            .get(&key)
            .is_some_and(|v| v.heights.is_known(&id))
    }

    /// Измеренная высота сообщения: по ней ВНЕ экрана можно зарезервировать место вместо
    /// отрисовки (`None` — сообщение ещё не измерено, его надо рисовать).
    pub fn known_height(&self, key: ViewKey, id: MessageId) -> Option<f32> {
        self.message_views.get(&key)?.heights.get(&id)
    }

    /// Запомнить высоты сообщений, измеренные до отрисовки.
    pub fn record_heights(&mut self, key: ViewKey, heights: &[(MessageId, f32)]) {
        if let Some(view) = self.message_views.get_mut(&key) {
            for &(id, h) in heights {
                view.heights.record(id, h);
            }
        }
    }

    /// Пересчитать спейсеры и компенсацию прокрутки по обновлённому кэшу высот.
    pub fn refresh_message_view(&mut self, key: ViewKey, frame: &mut ViewFrame) {
        self.layout_message_view(key, frame);
    }

    /// Спейсеры вокруг окон и сдвиг прокрутки, предсказанный до отрисовки.
    ///
    /// Длина ленты = высота показанного диапазона: рисуются сообщения, которые одновременно
    /// показаны и загружены окнами, а показанные, но выгруженные из окон — спейсеры (по
    /// измеренным высотам, поэтому длина полосы сохраняется, пока сообщения выгружены).
    fn layout_message_view(&mut self, key: ViewKey, frame: &mut ViewFrame) {
        let conv = key.0;
        let empty = MessageMaster::default();
        let master = master_ref(&self.messages_by_chat, &self.servers, conv).unwrap_or(&empty);
        let len = master.len();
        let Some(view) = self.message_views.get_mut(&key) else {
            return;
        };

        let (rev_start, rev_end) = reveal_range(view.revealed, master).unwrap_or((len, len));
        let held = view.view.span().unwrap_or((len, len));
        let lo = held.0.clamp(rev_start, rev_end);
        let hi = held.1.clamp(lo, rev_end);

        // Контент над якорем мог измениться между кадрами (показана новая порция, пришла
        // история, измерены новые сообщения). Компенсируем это сразу, до отрисовки —
        // иначе один кадр ленты "прыгнет".
        frame.scroll_to = frame.residual_scroll;
        view.applied_shift = 0.0;
        if let (Some((anchor_id, prev_model)), Some(offset)) =
            (view.anchor_model_y, view.offset_eff)
            && let Some(idx) = master.get_index_of(&anchor_id)
        {
            let model_now = view.heights.range_height(master, rev_start, idx);
            let delta = model_now - prev_model;
            if delta.abs() > 0.5 {
                view.applied_shift = delta;
                frame.scroll_to = Some((offset + delta).max(0.0));
            }
        }

        frame.reveal = (rev_start, rev_end);
        frame.above_px = view.heights.range_height(master, rev_start, lo);
        frame.below_px = view.heights.range_height(master, hi, rev_end);
    }

    /// Конец кадра ленты: запоминает измеренные высоты, выбирает якорь и считает
    /// компенсацию прокрутки для следующего кадра. `true` — компенсация назначена,
    /// нужен ещё один кадр.
    pub fn end_message_view(&mut self, key: ViewKey, report: ViewReport) -> bool {
        let ViewReport {
            mut positions,
            offset,
            viewport_h,
            content_h,
            content_w,
        } = report;
        let at_bottom = offset + viewport_h >= content_h - 1.0;
        let master = master_ref(&self.messages_by_chat, &self.servers, key.0);
        let Some(view) = self.message_views.get_mut(&key) else {
            return false;
        };
        for &(id, top, bottom) in &positions {
            view.heights.record(id, bottom - top);
        }
        let outcome = view.tracker.end_frame(
            &positions,
            offset,
            viewport_h,
            at_bottom,
            view.applied_shift,
        );
        let scroll_to = outcome.scroll_to;
        view.scroll_to = scroll_to;
        view.content_width = content_w;
        view.offset_eff = Some(scroll_to.unwrap_or(offset));
        view.anchor = outcome.anchor;
        view.last_visible = outcome.last_visible;
        // У низа ленту ведёт stick_to_bottom — предсказывать сдвиг там не нужно.
        view.anchor_model_y = match (outcome.anchor, master) {
            (Some(id), Some(master)) if !at_bottom => {
                let (rev_start, _) = reveal_range(view.revealed, master).unwrap_or((0, 0));
                master
                    .get_index_of(&id)
                    .map(|idx| (id, view.heights.range_height(master, rev_start, idx)))
            }
            _ => None,
        };
        positions.clear();
        view.positions = positions;
        scroll_to.is_some()
    }

    /// Добавить сообщение в конец беседы. Id назначает менеджер. Уведомляются только панели,
    /// у которых в окне есть место для этого сообщения (то есть те, что внизу ленты).
    pub fn push_message(
        &mut self,
        conv: ConvKey,
        build: impl FnOnce(MessageId) -> ChatMessageItem,
    ) -> Option<MessageId> {
        let master = master_mut(&mut self.messages_by_chat, &mut self.servers, conv, true)?;
        let prev_last = master.last().map(|(id, _)| *id);
        let id = next_message_id(master);
        master.insert(id, Arc::new(build(id)));
        let idx = master.len() - 1;
        let master = &*master;
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            view.view.on_append(master, idx);
            // Пользователь уже "дошёл до конца" — новое сообщение сразу становится показанным.
            if let Some((_, last)) = &mut view.revealed
                && Some(*last) == prev_last
            {
                *last = id;
            }
        }
        Some(id)
    }

    /// Изменить сообщение. Обновляется главная копия и только те окна, которые его содержат.
    pub fn update_message(
        &mut self,
        conv: ConvKey,
        id: MessageId,
        edit: impl FnOnce(&mut ChatMessageItem),
    ) -> bool {
        let Some(master) = master_mut(&mut self.messages_by_chat, &mut self.servers, conv, false)
        else {
            return false;
        };
        let Some(idx) = master.get_index_of(&id) else {
            return false;
        };
        let Some((_, slot)) = master.get_index_mut(idx) else {
            return false;
        };
        edit(Arc::make_mut(slot));
        let updated = Arc::clone(slot);
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            view.view.on_update(idx, &updated);
        }
        true
    }

    /// Сколько сообщений загружено в беседе (главная копия).
    pub fn message_count(&self, conv: ConvKey) -> usize {
        master_ref(&self.messages_by_chat, &self.servers, conv).map_or(0, |m| m.len())
    }

    /// Есть ли на сервере более старые сообщения, чем загруженные.
    pub fn has_older_messages(&self, conv: ConvKey) -> bool {
        self.history.get(&conv).is_some_and(|h| h.remaining > 0)
    }

    /// Идёт ли подгрузка истории (чтобы UI перерисовывался, пока она не придёт).
    pub fn history_pending(&self) -> bool {
        self.history.values().any(|h| h.ready_at.is_some())
    }

    /// Панель, которую не рисовали в этом и прошлом кадре, считается закрытой:
    /// её окна отбрасываются, менеджер перестаёт её уведомлять.
    fn prune_message_views(&mut self, frame: u64) {
        self.message_views
            .retain(|_, v| v.last_frame.saturating_add(1) >= frame);
    }

    fn request_older(&mut self, conv: ConvKey, now: f64) {
        if let Some(h) = self.history.get_mut(&conv)
            && h.seeded
            && h.remaining > 0
            && h.ready_at.is_none()
        {
            h.ready_at = Some(now + MOCK_LATENCY_SECS);
        }
    }

    fn poll_history(&mut self, now: f64) {
        let ready: Vec<ConvKey> = self
            .history
            .iter()
            .filter(|(_, h)| h.ready_at.is_some_and(|t| t <= now))
            .map(|(k, _)| *k)
            .collect();
        for conv in ready {
            self.load_older_page(conv);
        }
    }

    /// Первое открытие беседы с мок-историей: приходят самые новые сообщения.
    fn seed_mock_history(&mut self, conv: ConvKey) {
        let Some(h) = self.history.get_mut(&conv) else {
            return;
        };
        if h.seeded {
            return;
        }
        h.seeded = true;
        let Some(master) = master_mut(&mut self.messages_by_chat, &mut self.servers, conv, true)
        else {
            return;
        };
        if !master.is_empty() {
            // В беседе уже есть свои сообщения — истории "на сервере" нет.
            h.remaining = 0;
            return;
        }
        let page = MOCK_FIRST_PAGE.min(h.remaining);
        h.remaining -= page;
        let is_channel = matches!(conv, ConvKey::Channel { .. });
        let mut rng = SimpleRng::new();
        for n in h.remaining..h.remaining + page {
            let id = mock_message_id(n);
            master.insert(id, Arc::new(mock_message(&mut rng, id, is_channel)));
        }
    }

    /// Пришла страница более старых сообщений: дописывается в начало главной копии.
    /// Индексы сдвигаются, поэтому окна вью этой беседы перестраиваются от якоря.
    fn load_older_page(&mut self, conv: ConvKey) {
        let Some(h) = self.history.get_mut(&conv) else {
            return;
        };
        h.ready_at = None;
        let page = MOCK_OLDER_PAGE.min(h.remaining);
        if page == 0 {
            return;
        }
        let Some(master) = master_mut(&mut self.messages_by_chat, &mut self.servers, conv, true)
        else {
            return;
        };
        h.remaining -= page;
        let is_channel = matches!(conv, ConvKey::Channel { .. });
        let mut rng = SimpleRng::new();
        let mut merged = MessageMaster::with_capacity(page + master.len());
        for n in h.remaining..h.remaining + page {
            let id = mock_message_id(n);
            merged.insert(id, Arc::new(mock_message(&mut rng, id, is_channel)));
        }
        merged.extend(master.drain(..));
        *master = merged;
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            view.view.invalidate();
        }
    }

    pub fn unread_notifications_count(&self) -> usize {
        self.notifications.iter().filter(|n| n.unread).count()
    }
}

#[cfg(test)]
mod message_view_tests {
    use super::*;
    use crate::voxy_ui::messages::WINDOW_SIZE;

    const CHAT: ConvKey = ConvKey::Chat(1);
    const OTHER: ConvKey = ConvKey::Chat(2);
    const KEY: ViewKey = (CHAT, 0);

    fn item(id: MessageId, text: &str) -> ChatMessageItem {
        ChatMessageItem {
            id,
            author: "тест".into(),
            is_own: true,
            text: text.into(),
            timestamp: "сейчас".into(),
            attachment: None,
            reactions: Vec::new(),
        }
    }

    fn last_text(frame: &ViewFrame) -> Option<String> {
        frame.messages().last().map(|m| m.text.clone())
    }

    fn oldest_id(dm: &DataManager, conv: ConvKey) -> MessageId {
        let master = master_ref(&dm.messages_by_chat, &dm.servers, conv).expect("беседа есть");
        *master.get_index(0).expect("не пусто").0
    }

    /// Пользователь прокрутил к самому старому загруженному сообщению.
    fn scroll_to_oldest(dm: &mut DataManager, key: ViewKey) {
        let id = oldest_id(dm, key.0);
        dm.end_message_view(
            key,
            ViewReport {
                positions: vec![(id, 0.0, 100.0)],
                offset: 0.0,
                viewport_h: 300.0,
                content_h: 100_000.0,
                content_w: 480.0,
            },
        );
    }

    /// Пользователь смотрит на сообщения `first_idx..=last_idx` (индексы мастера).
    fn look_at(dm: &mut DataManager, key: ViewKey, first_idx: usize, last_idx: usize) {
        let master = master_ref(&dm.messages_by_chat, &dm.servers, key.0).expect("беседа есть");
        let first = *master.get_index(first_idx).expect("есть").0;
        let last = *master.get_index(last_idx).expect("есть").0;
        dm.end_message_view(
            key,
            ViewReport {
                positions: vec![(first, 0.0, 100.0), (last, 100.0, 200.0)],
                offset: 0.0,
                viewport_h: 150.0,
                content_h: 100_000.0,
                content_w: 480.0,
            },
        );
    }

    #[test]
    fn first_open_shows_only_the_newest_window_though_more_is_prefetched() {
        let mut dm = DataManager::default();
        let frame = dm.begin_message_view(KEY, 1, 0.0, 500.0);
        assert!(!frame.is_empty);
        assert_eq!(dm.message_count(CHAT), MOCK_FIRST_PAGE);
        assert!(dm.has_older_messages(CHAT));

        let held: usize = frame.windows.iter().flatten().map(|w| w.filled()).sum();
        assert_eq!(held, MOCK_FIRST_PAGE, "prefetch: окна уже держат все 40");
        assert_eq!(
            frame.messages().count(),
            WINDOW_SIZE,
            "а показано — только последние 20"
        );
        assert_eq!(
            frame.reveal,
            (MOCK_FIRST_PAGE - WINDOW_SIZE, MOCK_FIRST_PAGE)
        );
        assert_eq!(
            (frame.above_px, frame.below_px),
            (0.0, 0.0),
            "лента = ровно показанное"
        );
    }

    #[test]
    fn prefetched_window_joins_the_scrollbar_only_when_the_user_gets_close() {
        let mut dm = DataManager::default();
        dm.begin_message_view(KEY, 1, 0.0, 500.0);

        // читает посередине показанного — длина не меняется
        look_at(&mut dm, KEY, 30, 34);
        let frame = dm.begin_message_view(KEY, 2, 0.0, 500.0);
        assert_eq!(frame.messages().count(), WINDOW_SIZE);

        // подошёл к верхней границе — окно выше (уже загружено) становится показанным
        look_at(&mut dm, KEY, 23, 27);
        let frame = dm.begin_message_view(KEY, 3, 0.0, 500.0);
        assert_eq!(frame.reveal, (0, MOCK_FIRST_PAGE));
        assert_eq!(frame.messages().count(), MOCK_FIRST_PAGE);
    }

    #[test]
    fn scrollbar_length_survives_unloading_of_windows_that_were_shown() {
        let mut dm = DataManager::default();
        let mut now = 0.0;
        let mut frame_no = 1;
        let mut frame = dm.begin_message_view(KEY, frame_no, now, 500.0);
        // долго идём вверх: показанный диапазон растёт, история подгружается
        for _ in 0..40 {
            look_at(&mut dm, KEY, frame.reveal.0 + 2, frame.reveal.0 + 6);
            frame_no += 1;
            now += 1.0;
            frame = dm.begin_message_view(KEY, frame_no, now, 500.0);
        }
        let shown = frame.reveal.1 - frame.reveal.0;
        assert!(shown > 300, "показано {shown}");

        // прыжок к самым новым: окна уезжают вниз, а длина показанного остаётся спейсером
        let last = dm.message_count(CHAT) - 1;
        look_at(&mut dm, KEY, last - 6, last - 2);
        frame = dm.begin_message_view(KEY, frame_no + 1, now, 500.0);
        assert_eq!(
            frame.reveal.1 - frame.reveal.0,
            shown,
            "показанное не забыто"
        );
        assert!(
            frame.above_px > 0.0,
            "выгруженное показанное держит длину полосы"
        );
        assert_eq!(frame.below_px, 0.0);
        assert!(frame.messages().count() <= 3 * WINDOW_SIZE);
    }

    #[test]
    fn empty_conversation_has_no_windows_and_no_spacers() {
        let mut dm = DataManager::default();
        let key = (ConvKey::Chat(9999), 0);
        let frame = dm.begin_message_view(key, 1, 0.0, 500.0);
        assert!(frame.is_empty);
        assert_eq!(frame.messages().count(), 0);
        assert_eq!(frame.above_px, 0.0);
    }

    #[test]
    fn new_message_is_placed_into_the_already_held_bottom_window() {
        let mut dm = DataManager::default();
        dm.begin_message_view(KEY, 1, 0.0, 500.0);

        let id = dm
            .push_message(CHAT, |id| item(id, "новое сообщение"))
            .expect("беседа есть");
        // sync окна не пересобирает: сообщение могло попасть в кадр только через уведомление
        let frame = dm.begin_message_view(KEY, 2, 0.0, 500.0);
        assert_eq!(last_text(&frame).as_deref(), Some("новое сообщение"));
        assert_eq!(frame.messages().count(), WINDOW_SIZE + 1);
        assert_eq!(frame.messages().last().map(|m| m.id), Some(id));
    }

    #[test]
    fn pushed_ids_keep_the_chronological_order() {
        let mut dm = DataManager::default();
        dm.begin_message_view(KEY, 1, 0.0, 500.0);
        let a = dm.push_message(CHAT, |id| item(id, "a")).expect("есть");
        let b = dm.push_message(CHAT, |id| item(id, "b")).expect("есть");
        assert!(a.as_uuid() < b.as_uuid());
        let master = master_ref(&dm.messages_by_chat, &dm.servers, CHAT).expect("есть");
        assert!(
            master
                .keys()
                .zip(master.keys().skip(1))
                .all(|(x, y)| x.as_uuid() < y.as_uuid())
        );
    }

    #[test]
    fn update_changes_master_and_the_window_that_holds_the_message() {
        let mut dm = DataManager::default();
        dm.begin_message_view(KEY, 1, 0.0, 500.0);
        let id = dm.push_message(CHAT, |id| item(id, "до")).expect("есть");
        dm.begin_message_view(KEY, 2, 0.0, 500.0);

        assert!(dm.update_message(CHAT, id, |m| m.text = "после".into()));
        let frame = dm.begin_message_view(KEY, 3, 0.0, 500.0);
        assert_eq!(last_text(&frame).as_deref(), Some("после"));

        let master = master_ref(&dm.messages_by_chat, &dm.servers, CHAT).expect("есть");
        assert_eq!(master.get(&id).map(|m| m.text.as_str()), Some("после"));
        assert!(
            !dm.update_message(CHAT, MessageId::from_u128(1), |_| {}),
            "неизвестный id"
        );
    }

    #[test]
    fn update_does_not_touch_views_of_other_conversations() {
        let mut dm = DataManager::default();
        dm.begin_message_view(KEY, 1, 0.0, 500.0);
        let other_key = (OTHER, 0);
        let before = last_text(&dm.begin_message_view(other_key, 1, 0.0, 500.0));
        let id = dm.push_message(CHAT, |id| item(id, "x")).expect("есть");
        dm.update_message(CHAT, id, |m| m.text = "y".into());
        let after = last_text(&dm.begin_message_view(other_key, 2, 0.0, 500.0));
        assert_eq!(before, after);
    }

    #[test]
    fn view_that_stopped_drawing_is_dropped_and_no_longer_notified() {
        let mut dm = DataManager::default();
        dm.begin_message_view(KEY, 1, 0.0, 500.0);
        assert!(dm.message_views.contains_key(&KEY));

        // рисуется только другая панель
        dm.begin_message_view((OTHER, 0), 2, 0.0, 500.0);
        assert!(
            dm.message_views.contains_key(&KEY),
            "пропустила один кадр — ещё жива"
        );
        dm.begin_message_view((OTHER, 0), 3, 0.0, 500.0);
        assert!(
            !dm.message_views.contains_key(&KEY),
            "два кадра не рисовалась — отброшена"
        );
        assert!(dm.message_views.contains_key(&(OTHER, 0)));

        // сообщения по-прежнему принимаются, просто никого не уведомляют
        assert!(dm.push_message(CHAT, |id| item(id, "z")).is_some());
        let frame = dm.begin_message_view(KEY, 4, 0.0, 500.0);
        assert_eq!(
            last_text(&frame).as_deref(),
            Some("z"),
            "новая вью собрана из главной копии"
        );
    }

    #[test]
    fn two_panes_of_the_same_chat_have_independent_windows() {
        let mut dm = DataManager::default();
        let (a, b) = ((CHAT, 0), (CHAT, 1));
        dm.begin_message_view(a, 1, 0.0, 500.0);
        dm.begin_message_view(b, 1, 0.0, 500.0);
        let id = dm.push_message(CHAT, |id| item(id, "обоим")).expect("есть");
        assert_eq!(
            last_text(&dm.begin_message_view(a, 2, 0.0, 500.0)).as_deref(),
            Some("обоим")
        );
        assert_eq!(
            last_text(&dm.begin_message_view(b, 2, 0.0, 500.0)).as_deref(),
            Some("обоим")
        );
        dm.update_message(CHAT, id, |m| m.text = "оба обновились".into());
        assert_eq!(
            last_text(&dm.begin_message_view(a, 3, 0.0, 500.0)).as_deref(),
            Some("оба обновились")
        );
        assert_eq!(
            last_text(&dm.begin_message_view(b, 3, 0.0, 500.0)).as_deref(),
            Some("оба обновились")
        );
    }

    #[test]
    fn older_page_arrives_after_latency_and_keeps_order() {
        let mut dm = DataManager::default();
        dm.begin_message_view(KEY, 1, 0.0, 500.0);
        scroll_to_oldest(&mut dm, KEY);

        // запрос уходит, когда вью держит самое старое окно
        dm.begin_message_view(KEY, 2, 0.0, 500.0);
        assert!(dm.history_pending());
        dm.begin_message_view(KEY, 3, MOCK_LATENCY_SECS / 2.0, 500.0);
        assert_eq!(dm.message_count(CHAT), MOCK_FIRST_PAGE, "ещё не пришло");

        let frame = dm.begin_message_view(KEY, 4, MOCK_LATENCY_SECS + 0.01, 500.0);
        assert!(!dm.history_pending());
        assert_eq!(dm.message_count(CHAT), MOCK_FIRST_PAGE + MOCK_OLDER_PAGE);
        assert!(frame.messages().count() > 0);

        let master = master_ref(&dm.messages_by_chat, &dm.servers, CHAT).expect("есть");
        assert!(
            master
                .keys()
                .zip(master.keys().skip(1))
                .all(|(x, y)| x.as_uuid() < y.as_uuid())
        );
    }

    #[test]
    fn scrolling_up_loads_all_history() {
        let mut dm = DataManager::default();
        let mut now = 0.0;
        let mut frame_no = 1;
        dm.begin_message_view(KEY, frame_no, now, 500.0);
        for _ in 0..200 {
            if !dm.has_older_messages(CHAT) {
                break;
            }
            scroll_to_oldest(&mut dm, KEY);
            now += 1.0;
            frame_no += 1;
            dm.begin_message_view(KEY, frame_no, now, 500.0);
        }
        assert!(!dm.has_older_messages(CHAT));
        assert_eq!(dm.message_count(CHAT), MOCK_HISTORY_TOTAL);
        // всё загружено, у верхнего края реальные сообщения
        scroll_to_oldest(&mut dm, KEY);
        let frame = dm.begin_message_view(KEY, frame_no + 1, now + 1.0, 500.0);
        assert!(frame.messages().count() > 0);
    }

    #[test]
    fn view_stays_on_the_anchor_message_when_history_is_prepended() {
        let mut dm = DataManager::default();
        dm.begin_message_view(KEY, 1, 0.0, 500.0);
        let anchor = {
            let master = master_ref(&dm.messages_by_chat, &dm.servers, CHAT).expect("есть");
            *master.get_index(10).expect("есть").0
        };
        dm.end_message_view(
            KEY,
            ViewReport {
                positions: vec![(anchor, 0.0, 100.0)],
                offset: 0.0,
                viewport_h: 300.0,
                content_h: 100_000.0,
                content_w: 480.0,
            },
        );
        dm.begin_message_view(KEY, 2, 0.0, 500.0); // держит окно 0 → просит историю
        let frame = dm.begin_message_view(KEY, 3, 1.0, 500.0); // страница пришла
        assert_eq!(dm.message_count(CHAT), MOCK_FIRST_PAGE + MOCK_OLDER_PAGE);
        assert!(
            frame.messages().any(|m| m.id == anchor),
            "якорь остался в окнах"
        );
    }
}
