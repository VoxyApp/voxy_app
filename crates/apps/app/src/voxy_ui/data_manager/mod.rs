//! `DataManager` — facade over the `store/` sub-stores.
//!
//! The god-object `DataManager` (2351 lines, 28 pub fields) is being decomposed
//! into narrow stores (`AuthStore`, `CallStore`, `ChatStore`, `ServerStore`,
//! `UiStore`). This module keeps the legacy `DataManager` struct for backward
//! compatibility during migration. The shared types live in `data::types`.

pub mod store;

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;
use rustc_hash::FxHashMap;

use lib_protocol::identifiers::{IdUuid, MessageId};

pub use crate::voxy_ui::data::mock::{
    FAKE_HISTORY_MESSAGES, MOCK_FIRST_PAGE, MOCK_HISTORY_TOTAL, MOCK_ID_BASE, MOCK_LATENCY_SECS,
    MOCK_OLDER_PAGE, MockHistory, SimpleRng, mock_message, mock_message_id, next_message_id,
};
pub use crate::voxy_ui::data::message_view::{
    MessageMaster, MessageView, ViewFrame, ViewReport, master_ref, master_mut,
};
pub use crate::voxy_ui::data::types::{
    ActiveCallState, AppScreen, AuthState, BottomNavTab, ChatMessageItem, ChatPreview, ChatTab,
    ContactItem, ConvKey, FilePreviewState, GroupMember, InspectedUserPopup,
    MediaGalleryItem, MessageAttachment, NotificationItem, PaneContextState,
    PreviewMediaKind, ReactionKind, ReadReceipt, ScreenNavAction, SearchContext, ServerChannel,
    ServerChannelKind, ServerItem, UploadQueueItem, UserProfile, ViewKey,
    VoiceParticipant,
};
use crate::voxy_ui::data_manager::store::{AuthStore, CallStore, ChatStore, MessageViewStore, ServerStore, UiStore};
use crate::voxy_ui::TransferState;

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
}

// --- accessor methods -------------------------------------------------------

impl DataManager {
    // --- facade methods (replace &mut getter access) --------------------------

    pub fn is_logged_in(&self) -> bool {
        self.auth_store.auth.logged_in
    }

    pub fn set_logged_in(&mut self, logged: bool) {
        self.auth_store.auth.logged_in = logged;
    }

    pub fn select_chat(&mut self, chat_id: u64) {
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

    /// Returns a shared reference to the message master for a conversation.
    /// Needed when a read-only view spans both `ChatStore` and `ServerStore`.
    pub fn master_ref(&self, conv: ConvKey) -> Option<&MessageMaster> {
        master_ref(&self.chat_store.messages_by_chat, &self.server_store.servers, conv)
    }

    /// Returns an exclusive reference to the message master for a conversation.
    pub fn master_mut(&mut self, conv: ConvKey, create: bool) -> Option<&mut MessageMaster> {
        master_mut(&mut self.chat_store.messages_by_chat, &mut self.server_store.servers, conv, create)
    }
}

impl Default for DataManager {
    fn default() -> Self {
        let messages_by_chat: FxHashMap<u64, IndexMap<MessageId, Arc<ChatMessageItem>>> =
            FxHashMap::default();
        let srv1_msgs: FxHashMap<u64, IndexMap<MessageId, Arc<ChatMessageItem>>> =
            FxHashMap::default();
        let srv2_msgs: FxHashMap<u64, IndexMap<MessageId, Arc<ChatMessageItem>>> =
            FxHashMap::default();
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
        };

        let chat_store = ChatStore {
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
            messages_by_chat,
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
            search_selected_chat_ids: HashSet::new(),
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
            embedded_rects: FxHashMap::default(),
            pane_contexts: FxHashMap::default(),
            active_surface_key: None,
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

        let message_view_store = MessageViewStore {
            message_views: FxHashMap::default(),
            history,
        };

        Self {
            auth_store,
            chat_store,
            call_store,
            server_store,
            ui_store,
            message_view_store,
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
        self.message_view_store.message_views.clear();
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
        self.call_store.start_call_internal(channel_id, title, true, false, parts, now_secs);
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
            let fav_id = self.chat_store.chats.iter().map(|c| c.id).max().unwrap_or(0) + 1;
            self.chat_store.chats.push(ChatPreview {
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
                    username: self.auth_store.profile.username.clone(),
                    initials: "ИЗ".into(),
                    role: "Личные заметки".into(),
                    online: true,
                }],
            });
            self.chat_store.messages_by_chat.entry(fav_id).or_insert_with(|| {
                let mut map = IndexMap::new();
                let msg_id = MessageId::from_u128(self.chat_store.next_msg_id as u128);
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

        let new_id = self.chat_store.chats.iter().map(|c| c.id).max().unwrap_or(0) + 1;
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
                    username: self.auth_store.profile.username.clone(),
                    initials: "ИЗ".into(),
                    role: "Участник".into(),
                    online: true,
                },
            ],
        });
        self.chat_store.messages_by_chat.entry(new_id).or_default();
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
        let conv = key.0;
        self.poll_history(now);
        self.prune_message_views(frame);
        self.seed_mock_history(conv);

        let loading_older = self.message_view_store.history
            .get(&conv)
            .is_some_and(|h| h.ready_at.is_some());
        let empty = MessageMaster::default();
        let master = master_ref(&self.chat_store.messages_by_chat, &self.server_store.servers, conv).unwrap_or(&empty);
        let len = master.len();

        let view = self.message_view_store.message_views
            .entry(key)
            .or_insert_with(|| MessageView::new(conv));
        view.last_frame = frame;
        view.heights.set_width(width);

        let anchor_idx = view
            .anchor
            .and_then(|id| master.get_index_of(&id))
            .unwrap_or(len.saturating_sub(1));
        view.view.sync(master, anchor_idx);

        let mut out = ViewFrame {
            windows: view.view.windows().clone(),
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

    pub fn is_height_known(&self, key: ViewKey, id: MessageId) -> bool {
        self.message_view_store.message_views
            .get(&key)
            .is_some_and(|v| v.heights.is_known(&id))
    }

    pub fn record_heights(&mut self, key: ViewKey, heights: &[(MessageId, f32)]) {
        if let Some(view) = self.message_view_store.message_views.get_mut(&key) {
            for &(id, h) in heights {
                view.heights.record(id, h);
            }
        }
    }

    pub fn refresh_message_view(&mut self, key: ViewKey, frame: &mut ViewFrame) {
        self.layout_message_view(key, frame);
    }

    fn layout_message_view(&mut self, key: ViewKey, frame: &mut ViewFrame) {
        let conv = key.0;
        let has_older = self.has_older_messages(conv);
        let empty = MessageMaster::default();
        let master = master_ref(&self.chat_store.messages_by_chat, &self.server_store.servers, conv).unwrap_or(&empty);
        let len = master.len();
        let Some(view) = self.message_view_store.message_views.get_mut(&key) else {
            return;
        };

        let (span_start, span_end) = view.view.span().unwrap_or((len, len));
        view.fake_above_px = if has_older {
            FAKE_HISTORY_MESSAGES * view.heights.avg()
        } else {
            0.0
        };

        frame.scroll_to = frame.residual_scroll;
        view.applied_shift = 0.0;
        if let (Some((anchor_id, prev_model)), Some(offset)) =
            (view.anchor_model_y, view.offset_eff)
            && let Some(idx) = master.get_index_of(&anchor_id)
        {
            let model_now = view.fake_above_px + view.heights.range_height(master, 0, idx);
            let delta = model_now - prev_model;
            if delta.abs() > 0.5 {
                view.applied_shift = delta;
                frame.scroll_to = Some((offset + delta).max(0.0));
            }
        }

        frame.above_px = view.fake_above_px + view.heights.range_height(master, 0, span_start);
        frame.below_px = view.heights.range_height(master, span_end, len);
    }

    pub fn end_message_view(&mut self, key: ViewKey, report: ViewReport) -> bool {
        let ViewReport {
            mut positions,
            offset,
            viewport_h,
            content_h,
            content_w,
        } = report;
        let at_bottom = offset + viewport_h >= content_h - 1.0;
        let master = master_ref(&self.chat_store.messages_by_chat, &self.server_store.servers, key.0);
        let Some(view) = self.message_view_store.message_views.get_mut(&key) else {
            return false;
        };
        for &(id, top, bottom) in &positions {
            view.heights.record(id, bottom - top);
        }
        let outcome = view
            .tracker
            .end_frame(&positions, offset, at_bottom, view.applied_shift);
        let mut scroll_to = outcome.scroll_to;
        if view.fake_above_px > 0.0 && scroll_to.unwrap_or(offset) < view.fake_above_px - 0.5 {
            scroll_to = Some(view.fake_above_px);
        }
        view.scroll_to = scroll_to;
        view.content_width = content_w;
        view.offset_eff = Some(scroll_to.unwrap_or(offset));
        view.anchor = outcome.anchor;
        view.anchor_model_y = match (outcome.anchor, master) {
            (Some(id), Some(master)) if !at_bottom => master.get_index_of(&id).map(|idx| {
                (
                    id,
                    view.fake_above_px + view.heights.range_height(master, 0, idx),
                )
            }),
            _ => None,
        };
        positions.clear();
        view.positions = positions;
        scroll_to.is_some()
    }

    pub fn push_message(
        &mut self,
        conv: ConvKey,
        build: impl FnOnce(MessageId) -> ChatMessageItem,
    ) -> Option<MessageId> {
        let master = master_mut(&mut self.chat_store.messages_by_chat, &mut self.server_store.servers, conv, true)?;
        let id = next_message_id(master);
        master.insert(id, Arc::new(build(id)));
        let idx = master.len() - 1;
        let master = &*master;
        for view in self.message_view_store.message_views.values_mut().filter(|v| v.conv == conv) {
            view.view.on_append(master, idx);
        }
        Some(id)
    }

    pub fn update_message(
        &mut self,
        conv: ConvKey,
        id: MessageId,
        edit: impl FnOnce(&mut ChatMessageItem),
    ) -> bool {
        let Some(master) = master_mut(&mut self.chat_store.messages_by_chat, &mut self.server_store.servers, conv, false)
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
        for view in self.message_view_store.message_views.values_mut().filter(|v| v.conv == conv) {
            view.view.on_update(idx, &updated);
        }
        true
    }

    pub fn message_count(&self, conv: ConvKey) -> usize {
        master_ref(&self.chat_store.messages_by_chat, &self.server_store.servers, conv).map_or(0, |m| m.len())
    }

    pub fn has_older_messages(&self, conv: ConvKey) -> bool {
        self.message_view_store.history.get(&conv).is_some_and(|h| h.remaining > 0)
    }

    pub fn history_pending(&self) -> bool {
        self.message_view_store.history.values().any(|h| h.ready_at.is_some())
    }

    fn prune_message_views(&mut self, frame: u64) {
        self.message_view_store.message_views
            .retain(|_, v| v.last_frame.saturating_add(1) >= frame);
    }

    fn request_older(&mut self, conv: ConvKey, now: f64) {
        if let Some(h) = self.message_view_store.history.get_mut(&conv)
            && h.seeded
            && h.remaining > 0
            && h.ready_at.is_none()
        {
            h.ready_at = Some(now + MOCK_LATENCY_SECS);
        }
    }

    fn poll_history(&mut self, now: f64) {
        let ready: Vec<ConvKey> = self.message_view_store.history
            .iter()
            .filter(|(_, h)| h.ready_at.is_some_and(|t| t <= now))
            .map(|(k, _)| *k)
            .collect();
        for conv in ready {
            self.load_older_page(conv);
        }
    }

    fn seed_mock_history(&mut self, conv: ConvKey) {
        let Some(h) = self.message_view_store.history.get_mut(&conv) else {
            return;
        };
        if h.seeded {
            return;
        }
        h.seeded = true;
        let Some(master) = master_mut(&mut self.chat_store.messages_by_chat, &mut self.server_store.servers, conv, true)
        else {
            return;
        };
        if !master.is_empty() {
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

    fn load_older_page(&mut self, conv: ConvKey) {
        let Some(h) = self.message_view_store.history.get_mut(&conv) else {
            return;
        };
        h.ready_at = None;
        let page = MOCK_OLDER_PAGE.min(h.remaining);
        if page == 0 {
            return;
        }
        let Some(master) = master_mut(&mut self.chat_store.messages_by_chat, &mut self.server_store.servers, conv, true)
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
        for view in self.message_view_store.message_views.values_mut().filter(|v| v.conv == conv) {
            view.view.invalidate();
        }
    }
}

#[cfg(test)]
mod tests;
