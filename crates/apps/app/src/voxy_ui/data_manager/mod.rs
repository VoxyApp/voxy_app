//! `DataManager` — facade over the `store/` sub-stores.
//!
//! The god-object `DataManager` (2351 lines, 28 pub fields) is being decomposed
//! into narrow stores (`AuthStore`, `CallStore`, `ChatStore`, `ServerStore`,
//! `UiStore`). This module keeps the legacy `DataManager` struct for backward
//! compatibility during migration. The shared types live in `data::types`.

pub mod store;
pub use store::message_view::DeliveryState;

use rustc_hash::{FxHashMap, FxHashSet};
use voxy_common::components::text::GalleyCache;

use lib_protocol::identifiers::{IdUuid, MessageId};

use crate::voxy_ui::TransferState;
pub use crate::voxy_ui::data::message_view::{MessageMaster, MessageView, ViewFrame, ViewReport};
pub use crate::voxy_ui::data::mock::{
    FAKE_HISTORY_MESSAGES, MOCK_FIRST_PAGE, MOCK_HISTORY_TOTAL, MOCK_ID_BASE, MOCK_LATENCY_SECS,
    MOCK_OLDER_PAGE, MockHistory, SimpleRng, mock_message, mock_message_id, next_message_id,
};
pub use crate::voxy_ui::data::types::{
    ActiveCallState, AppScreen, AuthState, BottomNavTab, ChatMessageItem, ChatPreview, ChatTab,
    ContactItem, ConvKey, FilePreviewState, GroupMember, InspectedUserPopup, MediaGalleryItem,
    MessageAttachment, NotificationItem, PaneContextState, PreviewMediaKind, ReactionKind,
    ReadReceipt, ScreenNavAction, SearchContext, ServerChannel, ServerChannelKind, ServerItem,
    UploadQueueItem, UserProfile, ViewKey, VoiceParticipant,
};
use crate::voxy_ui::data_manager::store::{
    AuthStore, CallStore, ChatStore, MessageViewStore, ServerStore, UiStore,
};

// ---------------------------------------------------------------------------
// DataManager — composed facade over sub-stores
// ---------------------------------------------------------------------------

pub struct DataManager {
    auth_store: AuthStore,
    chat_store: ChatStore,
    call_store: CallStore,
    server_store: ServerStore,
    ui_store: UiStore,
    message_view_store: MessageViewStore,
    /// Раскладки текста сообщений: попадание — без сборки `LayoutJob` и без аллокаций.
    text_cache: GalleyCache<
        MessageId,
        Option<std::sync::Arc<[voxy_common::components::text::mention::MentionSpan]>>,
    >,
    /// Готовая геометрия пузырей неизменившихся сообщений.
    bubble_cache: crate::voxy_ui::data::bubble_cache::BubbleCache,
}

// --- accessor methods -------------------------------------------------------

impl DataManager {
    /// Attach L2/L3 with persistent server IDs, never positional indices.
    pub fn attach_message_runtime(&mut self, runtime: crate::message_runtime::MessageRuntime) {
        let chats = self.chat_store.chats.iter().map(|chat| {
            (
                ConvKey::Chat(chat.id),
                crate::message_server::ConversationId::Chat(chat.id),
            )
        });
        let channels =
            self.server_store
                .servers
                .iter()
                .enumerate()
                .flat_map(|(server_idx, server)| {
                    server.channels.iter().map(move |channel| {
                        (
                            ConvKey::Channel {
                                server_idx,
                                channel_id: channel.id,
                            },
                            crate::message_server::ConversationId::Channel {
                                server_id: server.id,
                                channel_id: channel.id,
                            },
                        )
                    })
                });
        self.message_view_store
            .attach_runtime(runtime, chats.chain(channels));
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn shutdown_message_runtime(
        &mut self,
        sender: crossfire::oneshot::TxOneshot<Result<(), String>>,
    ) {
        self.message_view_store.shutdown_runtime(sender);
    }

    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn take_message_runtime(&mut self) -> Option<crate::message_runtime::MessageRuntime> {
        self.message_view_store.take_runtime()
    }

    /// Ревизия сообщений и доставки (для кэша панелей).
    pub fn message_data_rev(&self) -> u64 {
        self.message_view_store.data_rev()
    }

    pub fn keep_message_views_alive(&mut self, conv: ConvKey) {
        self.message_view_store.keep_views_alive(conv);
    }

    /// Идёт ли загрузка истории: пока идёт, кэшировать панели нельзя.
    pub fn message_history_pending(&self) -> bool {
        self.message_view_store.history_pending()
    }

    pub fn tick_message_runtime(&mut self, frame: u64) {
        self.message_view_store.tick_runtime(frame);
    }

    pub fn message_runtime_error(&self, conv: ConvKey) -> Option<&str> {
        self.message_view_store.runtime_error(conv)
    }

    pub fn delivery_state(&self, conv: ConvKey, id: MessageId) -> Option<&DeliveryState> {
        self.message_view_store.delivery_state(conv, id)
    }

    pub fn retry_message(&mut self, conv: ConvKey, id: MessageId) {
        self.message_view_store.retry_message(conv, id);
    }

    pub fn retry_message_history(&mut self, conv: ConvKey) {
        self.message_view_store.retry_history(conv);
    }

    // --- facade methods (replace &mut getter access) --------------------------

    pub fn is_logged_in(&self) -> bool {
        self.auth_store.auth.logged_in
    }

    pub fn set_logged_in(&mut self, logged: bool) {
        self.auth_store.auth.logged_in = logged;
    }

    pub fn ensure_remote_registered(&mut self, conv: ConvKey) {
        match conv {
            ConvKey::Chat(id) => self
                .message_view_store
                .register_remote(conv, crate::message_server::ConversationId::Chat(id)),
            ConvKey::Channel {
                server_idx,
                channel_id,
            } => {
                if let Some(server) = self.server_store.servers.get(server_idx) {
                    self.message_view_store.register_remote(
                        conv,
                        crate::message_server::ConversationId::Channel {
                            server_id: server.id,
                            channel_id,
                        },
                    );
                }
            }
        }
    }

    pub fn select_chat(&mut self, chat_id: u64) {
        self.ensure_remote_registered(ConvKey::Chat(chat_id));
        self.chat_store.selected_chat_id = Some(chat_id);
    }

    pub fn selected_chat_id(&self) -> Option<u64> {
        self.chat_store.selected_chat_id
    }

    pub fn set_green_outline_chat_id(&mut self, chat_id: Option<u64>) {
        self.ui_store.green_outline_chat_id = chat_id;
    }

    pub fn green_outline_chat_id(&self) -> Option<u64> {
        self.ui_store.green_outline_chat_id
    }

    pub fn set_search_context(&mut self, ctx: SearchContext) {
        self.ui_store.search_context = ctx;
    }

    pub fn clear_popup_context(&mut self) {
        self.ui_store.popup_context_rect = None;
    }

    pub fn unread_notifications_count(&self) -> usize {
        self.ui_store.unread_notifications_count()
    }

    pub fn call_active(&self) -> bool {
        self.call_store.call.active
    }

    pub fn set_call_overlay_over_chat(&mut self, v: bool) {
        self.call_store.call.overlay_over_chat = v;
    }

    pub fn set_call_active(&mut self, active: bool) {
        self.call_store.call.active = active;
    }

    pub fn call_mic_muted(&self) -> bool {
        self.call_store.call.mic_muted
    }

    pub fn toggle_call_mic(&mut self) {
        self.call_store.call.mic_muted = !self.call_store.call.mic_muted;
    }

    pub fn close_voice_tab_requested(&self) -> bool {
        self.call_store.call.close_voice_tab_requested
    }

    pub fn set_close_voice_tab_requested(&mut self, v: bool) {
        self.call_store.call.close_voice_tab_requested = v;
    }

    pub fn joined_voice_channel_id(&self) -> Option<u64> {
        self.call_store.joined_voice_channel_id
    }

    pub fn set_joined_voice_channel_id(&mut self, id: Option<u64>) {
        self.call_store.joined_voice_channel_id = id;
    }

    pub fn auth(&mut self) -> &mut AuthStore {
        &mut self.auth_store
    }

    /// Чтение без `&mut`: ревизии кэша панелей считаются по общей ссылке.
    pub fn chat_store_ref(&self) -> &ChatStore {
        &self.chat_store
    }

    pub fn call_store_ref(&self) -> &CallStore {
        &self.call_store
    }

    pub fn ui_store_ref(&self) -> &UiStore {
        &self.ui_store
    }

    pub fn chats(&mut self) -> &mut ChatStore {
        &mut self.chat_store
    }

    pub fn call(&mut self) -> &mut CallStore {
        &mut self.call_store
    }

    pub fn server(&mut self) -> &mut ServerStore {
        &mut self.server_store
    }

    pub fn ui(&mut self) -> &mut UiStore {
        &mut self.ui_store
    }

    /// Borrow current L1 revisions without exposing mutable payload storage.
    pub fn master_ref(&self, conv: ConvKey) -> Option<&MessageMaster> {
        self.message_view_store.master_ref(conv)
    }

    pub fn servers_ref(&self) -> &[ServerItem] {
        &self.server_store.servers
    }
}

impl Default for DataManager {
    fn default() -> Self {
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

        let auth_store = AuthStore {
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
            cached_username_sig: std::cell::Cell::new((0, 0, 0)),
        };

        let chat_store = ChatStore {
            chats: vec![
                ChatPreview {
                    id: 1,
                    title: "Аня Соколова".into(),
                    initials: None,
                    sender_prefix: None,
                    preview_text: "Приложила демо-запись интерфейса".into(),
                    typing_until: None,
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
                    typing_until: None,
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
                    typing_until: None,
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
                    preview_text: "Созвонимся после обеда?".into(),
                    typing_until: None,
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

            selected_chat_id: None,
            next_msg_id: 100,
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
            chat_drafts: FxHashMap::default(),
            chat_staged_files: FxHashMap::default(),
            search_selected_chat_ids: FxHashSet::default(),
        };

        let call_store = CallStore {
            call: ActiveCallState::default(),
            joined_voice_channel_id: None,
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
        };

        let server_store = ServerStore {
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
                },
            ],
            selected_server_id: None,
            server_list_collapsed: false,
            selected_server_channel_id: None,
            server_drafts: FxHashMap::default(),
            channel_staged_files: FxHashMap::default(),
        };

        let ui_store = UiStore {
            search_context: SearchContext::ChatList,
            search_query: String::new(),
            popup_context_rect: None,
            green_outline_chat_id: None,
            local_search_chat_id: None,
            local_search_query: String::new(),
            local_file_chat_id: None,
            active_dialog_rect: None,
            pane_contexts: FxHashMap::default(),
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
            user_notes,
            file_preview: None,
            group_profile_overlay_chat_id: None,
            inspected_user: None,
            inspect_seq: 0,
        };

        let message_view_store = MessageViewStore::with_mock_history(history);

        Self {
            auth_store,
            chat_store,
            call_store,
            server_store,
            ui_store,
            message_view_store,
            text_cache: GalleyCache::default(),
            bubble_cache: Default::default(),
        }
    }
}

impl DataManager {
    pub fn logout(&mut self) {
        self.auth_store.auth.logged_in = false;
        self.call_store.call.active = false;
        self.call_store.joined_voice_channel_id = None;
        self.ui_store.file_preview = None;
        self.ui_store.inspected_user = None;
        self.ui_store.group_profile_overlay_chat_id = None;
        self.message_view_store.clear_views();
    }

    pub fn push_mention_notifications(&mut self, chat_id: u64, author: &str, text: &str) {
        let chat_title = self
            .chat_store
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
            let id = self.ui_store.next_notif_id;
            self.ui_store.next_notif_id += 1;
            let initials: String = author
                .split_whitespace()
                .filter_map(|w| w.chars().next())
                .take(2)
                .collect::<String>()
                .to_uppercase();
            self.ui_store.notifications.insert(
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

    pub fn start_server_call(&mut self, channel_id: u64, title: String, now_secs: f64) {
        for s in &mut self.server_store.servers {
            for c in &mut s.channels {
                if c.id == channel_id && !c.active_users.iter().any(|u| u == "Вы") {
                    c.active_users.push("Вы".into());
                }
            }
        }
        let mut parts: Vec<String> = self
            .server_store
            .servers
            .iter()
            .flat_map(|s| s.channels.iter())
            .find(|c| c.id == channel_id)
            .map(|c| c.active_users.clone())
            .unwrap_or_default();
        if !parts.iter().any(|u| u == "Вы") {
            parts.push("Вы".into());
        }
        self.call_store
            .start_call_internal(channel_id, title, true, false, parts, now_secs);
    }

    pub fn end_call(&mut self) {
        self.call_store.call.active = false;
        self.call_store.call.cam_setup_open = false;
        self.call_store.call.participants.clear();
        self.call_store.joined_voice_channel_id = None;
        for s in &mut self.server_store.servers {
            for c in &mut s.channels {
                c.active_users.retain(|u| u != "Вы" && u != "Избранное");
            }
        }
    }

    pub fn inspect_user_by_handle_or_name(&mut self, handle_or_name: &str) {
        self.inspect_user_at(handle_or_name, None);
    }

    /// Сбрасывает истёкшие дедлайны `typing_until` и возвращает ближайшее время истечения
    /// среди оставшихся активных индикаторов (если они есть).
    pub fn sweep_typing_deadlines(&mut self, now: f64) -> Option<f64> {
        let mut earliest: Option<f64> = None;
        for chat in &mut self.chat_store.chats {
            if let Some(until) = chat.typing_until {
                if now >= until {
                    chat.typing_until = None;
                } else {
                    earliest = Some(earliest.map_or(until, |e| e.min(until)));
                }
            }
        }
        earliest
    }

    pub fn inspect_user_at(&mut self, handle_or_name: &str, anchor: Option<[f32; 2]>) {
        let clean = handle_or_name.trim().trim_start_matches('@').to_lowercase();
        let is_self_user = clean == "me"
            || clean
                == self
                    .auth_store
                    .profile
                    .username
                    .trim()
                    .trim_start_matches('@')
                    .to_lowercase()
            || clean == self.auth_store.profile.full_name.to_lowercase();
        let contact = self.chat_store.contacts.iter().find(|c| {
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
            self.auth_store.profile.role.clone()
        } else {
            contact
                .map(|c| c.role_or_status.clone())
                .unwrap_or_else(|| "Участник".into())
        };
        let linked_chat_id = contact.and_then(|c| c.linked_chat_id);
        let volume = self
            .call_store
            .voice_participants
            .iter()
            .find(|p| p.name == display_name)
            .map(|p| p.volume)
            .unwrap_or(0.85);

        self.ui_store.inspect_seq = self.ui_store.inspect_seq.wrapping_add(1);
        self.ui_store.inspected_user = Some(InspectedUserPopup {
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
            .auth_store
            .profile
            .username
            .trim()
            .trim_start_matches('@')
            .to_lowercase();
        let is_self = low == "me"
            || low == "вы"
            || low == "избранное"
            || low == self_handle
            || trimmed.eq_ignore_ascii_case(&self.auth_store.profile.full_name);

        if is_self {
            if let Some(ch) = self
                .chat_store
                .chats
                .iter()
                .find(|c| !c.is_group && c.title == "Избранное")
            {
                self.chat_store.selected_chat_id = Some(ch.id);
                return ch.id;
            }
            let fav_id = self
                .chat_store
                .chats
                .iter()
                .map(|c| c.id)
                .max()
                .unwrap_or(0)
                + 1;
            self.chat_store.chats.push(ChatPreview {
                id: fav_id,
                title: "Избранное".into(),
                initials: Some("ИЗ".into()),
                sender_prefix: None,
                preview_text: "Личные заметки, черновики и важные ссылки".into(),
                typing_until: None,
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
                    username: self.auth_store.profile.username.clone(),
                    initials: "ИЗ".into(),
                    role: "Личные заметки".into(),
                    online: true,
                }],
            });
            let msg_id = MessageId::from_u128(self.chat_store.next_msg_id as u128);
            self.message_view_store.ensure_conversation(ConvKey::Chat(fav_id), Some(ChatMessageItem {
                    id: msg_id,
                    author: "Избранное".into(),
                    is_own: true,
                    text: "Здесь удобно хранить личные заметки, черновики сообщений и ссылки на нужные файлы, чтобы быстро вернуться к ним во время работы.".into(),
                    timestamp: "Сегодня".into(),
                    attachment: None,
                    reactions: vec![(ReactionKind::Heart, 1, true)],
                    rev: 0,
                }));
            self.ensure_remote_registered(ConvKey::Chat(fav_id));
            self.chat_store.next_msg_id += 1;
            self.chat_store.selected_chat_id = Some(fav_id);
            return fav_id;
        }

        if let Some(ch) = self
            .chat_store
            .chats
            .iter()
            .find(|c| !c.is_group && c.title.eq_ignore_ascii_case(trimmed))
        {
            self.chat_store.selected_chat_id = Some(ch.id);
            return ch.id;
        }

        let new_id = self
            .chat_store
            .chats
            .iter()
            .map(|c| c.id)
            .max()
            .unwrap_or(0)
            + 1;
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
        self.chat_store.chats.push(ChatPreview {
            id: new_id,
            title: trimmed.to_string(),
            initials: Some(init_str.clone()),
            sender_prefix: None,
            preview_text: "Новый личный диалог".into(),
            typing_until: None,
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
                    username: self.auth_store.profile.username.clone(),
                    initials: "ИЗ".into(),
                    role: "Участник".into(),
                    online: true,
                },
            ],
        });
        self.message_view_store
            .ensure_conversation(ConvKey::Chat(new_id), None);
        self.ensure_remote_registered(ConvKey::Chat(new_id));
        self.chat_store.selected_chat_id = Some(new_id);
        new_id
    }

    pub fn begin_message_view(
        &mut self,
        key: ViewKey,
        frame: u64,
        now: f64,
        width: f32,
    ) -> ViewFrame {
        self.text_cache.end_frame();
        let view = self
            .message_view_store
            .begin_message_view(key, frame, now, width);
        // Выгруженные из памяти сообщения больше не нужны и кэшу раскладок текста.
        let evicted = self.message_view_store.drain_evicted();
        if !evicted.is_empty() {
            let gone: FxHashSet<MessageId> = evicted.iter().copied().collect();
            for id in &evicted {
                self.text_cache.invalidate(id);
            }
            self.bubble_cache.retain(|(id, _)| !gone.contains(id));
        }
        view
    }

    /// Кэш геометрии пузырей.
    pub fn bubble_cache(&mut self) -> &mut crate::voxy_ui::data::bubble_cache::BubbleCache {
        &mut self.bubble_cache
    }

    /// Раскладка текста сообщения из кэша вместе со срезом найденных `@mention` (если есть).
    /// `build_mentions` вызывается только при новой ревизии `msg.rev`, `build` — только при промахе по ширине/стилю.
    pub fn message_galley_with_mentions(
        &mut self,
        ctx: &egui::Context,
        msg: &ChatMessageItem,
        theme_sig: u32,
        wrap_width: f32,
        build_mentions: impl FnOnce() -> Option<
            std::sync::Arc<[voxy_common::components::text::mention::MentionSpan]>,
        >,
        build: impl FnOnce(
            f32,
            &str,
            Option<&[voxy_common::components::text::mention::MentionSpan]>,
        ) -> egui::text::LayoutJob,
    ) -> (
        std::sync::Arc<egui::Galley>,
        Option<std::sync::Arc<[voxy_common::components::text::mention::MentionSpan]>>,
    ) {
        let style_gen = theme_sig ^ self.auth_store.username_hash();
        let Self {
            text_cache,
            auth_store,
            ..
        } = self;
        text_cache.get_or_layout_with_meta(
            ctx,
            msg.id,
            msg.rev,
            style_gen,
            wrap_width,
            build_mentions,
            |wrap, spans| build(wrap, &auth_store.profile.username, spans.as_deref()),
        )
    }

    /// Раскладка текста сообщения из кэша (совместимость со старым вызовом без возврата spans).
    pub fn message_galley(
        &mut self,
        ctx: &egui::Context,
        msg: &ChatMessageItem,
        theme_sig: u32,
        wrap_width: f32,
        build: impl FnOnce(f32, &str) -> egui::text::LayoutJob,
    ) -> std::sync::Arc<egui::Galley> {
        let (galley, _) = self.message_galley_with_mentions(
            ctx,
            msg,
            theme_sig,
            wrap_width,
            || None,
            |wrap, username, _| build(wrap, username),
        );
        galley
    }

    /// Измеренная высота строки сообщения (для отсечения невидимых пузырей).
    pub fn known_height(&self, key: ViewKey, id: MessageId) -> Option<f32> {
        self.message_view_store.known_height(key, id)
    }

    pub fn is_height_known(&self, key: ViewKey, id: MessageId) -> bool {
        self.message_view_store.is_height_known(key, id)
    }

    pub fn record_heights(&mut self, key: ViewKey, heights: &[(MessageId, f32)]) {
        self.message_view_store.record_heights(key, heights)
    }

    pub fn refresh_message_view(&mut self, key: ViewKey, frame: &mut ViewFrame) {
        self.message_view_store.refresh_message_view(key, frame)
    }

    pub fn end_message_view(&mut self, key: ViewKey, report: ViewReport) -> bool {
        self.message_view_store.end_message_view(key, report)
    }

    pub fn push_message(
        &mut self,
        conv: ConvKey,
        build: impl FnOnce(MessageId) -> ChatMessageItem,
    ) -> Option<MessageId> {
        let identity = match conv {
            ConvKey::Chat(id) => crate::message_server::ConversationId::Chat(id),
            ConvKey::Channel {
                server_idx,
                channel_id,
            } => {
                let server = self.server_store.servers.get(server_idx)?;
                crate::message_server::ConversationId::Channel {
                    server_id: server.id,
                    channel_id,
                }
            }
        };
        self.message_view_store.register_remote(conv, identity);
        self.message_view_store.push_message(conv, build)
    }

    pub fn update_message(
        &mut self,
        conv: ConvKey,
        id: MessageId,
        edit: impl FnOnce(&mut ChatMessageItem),
    ) -> bool {
        self.message_view_store.update_message(conv, id, edit)
    }

    pub fn message_count(&self, conv: ConvKey) -> usize {
        self.message_view_store.message_count(conv)
    }

    pub fn has_older_messages(&self, conv: ConvKey) -> bool {
        self.message_view_store.has_older_messages(conv)
    }

    pub fn history_pending(&self) -> bool {
        self.message_view_store.history_pending()
    }
}

#[cfg(test)]
mod tests;
