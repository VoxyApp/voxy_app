pub mod columns;
pub mod list_items;
pub mod message_feed;
pub mod popups;

use lib_protocol::identifiers::MessageId;
use lib_utils::time::Duration;

use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{
    PresenceStatus, TransferState, VoxyButton, VoxyTextInput, WaveformStyle, voxy_audio_waveform,
    voxy_presence_avatar, voxy_status_tag,
};
use crate::voxy_ui::theme::{Palette, VoxyTheme};
use crate::voxy_ui::{
    AppScreen, AuthState, BottomNavTab, ChatMessageItem, ChatPreview, ChatTab, ContactItem,
    ConvKey, DataManager, FilePreviewState, GroupMember, InspectedUserPopup, MediaGalleryItem,
    MessageAttachment, MessageView, NotificationItem, PreviewMediaKind, ReactionKind, ReadReceipt,
    ScreenNavAction, SearchContext, ServerChannel, ServerChannelKind, ServerItem, UploadQueueItem,
    UserProfile, ViewFrame, ViewKey, ViewReport, VoiceParticipant,
};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, Response,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};

/// В какой слот хозяина-Chats встраивается вложенная dock-панель.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatSlot {
    /// Под списком: плеер/профиль.
    List,
    /// Справа от списка: открытый чат (занимает всю область до нижнего края).
    Dialog,
}

/// Registry-owned bridge: lend UI state for one region, releasing it before embedding.
pub struct ChatDockAdapter<'a> {
    host_id: u32,
    slot_height: f32,
    render: &'a mut ChatRegionRenderer<'a>,
}

type ChatRegionRenderer<'a> = dyn FnMut(
        &mut Ui,
        Option<(ChatSlot, Rect)>,
        &mut dyn FnMut(&mut Ui, &mut ChatsScreenState, &mut DataManager),
    ) + 'a;

impl std::fmt::Debug for ChatDockAdapter<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatDockAdapter")
            .field("host_id", &self.host_id)
            .field("slot_height", &self.slot_height)
            .finish_non_exhaustive()
    }
}

impl<'a> ChatDockAdapter<'a> {
    pub fn new(host_id: u32, slot_height: f32, render: &'a mut ChatRegionRenderer<'a>) -> Self {
        Self {
            host_id,
            slot_height,
            render,
        }
    }

    fn with_state(
        &mut self,
        ui: &mut Ui,
        slot: Option<(ChatSlot, Rect)>,
        mut region: impl FnMut(&mut Ui, &mut ChatsScreenState, &mut DataManager),
    ) {
        (self.render)(ui, slot, &mut region);
    }

    /// Встроенный чат справа от списка: вся область `rect` отдаётся слоту `SLOT_CHAT`.
    fn show_dialog_slot(&mut self, ui: &mut Ui, rect: Rect) {
        self.with_state(ui, Some((ChatSlot::Dialog, rect)), |_, _, _| {});
        let _ = ui.allocate_rect(rect, Sense::hover());
    }

    fn show_list(&mut self, ui: &mut Ui, theme: &VoxyTheme, servers: bool, narrow: bool) {
        let host_id = self.host_id;
        let height = self.slot_height;
        let mut footer = None;
        self.with_state(ui, None, |ui, state, dm| {
            footer = Some(if servers {
                columns::show_servers_list_column(ui, state, dm, host_id, height, theme, narrow)
            } else {
                columns::show_chat_list_column(ui, state, dm, host_id, height, theme, narrow)
            });
        });
        if let Some((slot, nav, column)) = footer {
            // Chat list used to skip a zero-height slot; the server list always offered it.
            let slot = (servers || height > 0.0).then_some((ChatSlot::List, slot));
            self.with_state(ui, slot, |ui, state, _| {
                if nav.is_positive() {
                    let salt = if servers {
                        "servers_nav_region"
                    } else {
                        "chats_nav_region"
                    };
                    let mut nav_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt((salt, host_id))
                            .max_rect(nav)
                            .layout(Layout::top_down(Align::Min)),
                    );
                    nav_ui.set_clip_rect(nav);
                    list_items::show_floating_bottom_nav(&mut nav_ui, state, theme);
                }
                let _ = ui.allocate_rect(column, Sense::hover());
            });
        }
    }
}

/// Ширина левого списка: одна для чатов и серверов, без ступенчатых скачков при ресайзе окна.
pub const LIST_DEFAULT_W: f32 = 300.0;
const LIST_MIN_W: f32 = 220.0;
const LIST_MAX_W: f32 = 480.0;
const LIST_MIN_DIALOG_W: f32 = 240.0;
/// Ширина разделителя между списком и диалогом (заменяет прежний зазор в 10 px).
const LIST_HANDLE_W: f32 = 10.0;

pub struct ChatsScreenState {
    pub active_filter: ChatTab,
    pub active_nav: BottomNavTab,
    pub selected_chat_id: Option<u64>,
    pub main_chats_selected_id: Option<u64>,
    pub narrow_dialog_open: bool,
    pub attach_menu_open: bool,
    pub attach_menu_chat_id: Option<u64>,
    pub staged_files: Vec<(String, String)>,
    pub draft_message: String,
    pub playing_voice_msg_id: Option<MessageId>,
    pub open_settings_requested: bool,
    /// Выставляется при отрисовке видимых карточек/шапок чатов, если индикатор набора активен.
    pub has_visible_typing: bool,
    pub requested_search_context: Option<SearchContext>,
    pub open_group_profile_id: Option<u64>,
    pub start_call_for_chat: Option<(u64, String)>,
    pub start_server_call: Option<(u64, String)>,
    pub open_call_screen_requested: bool,
    pub open_chat_from_mention: Option<u64>,
    /// Shift + клик по чату в списке: открыть его в новой вкладке/панели.
    pub open_chat_in_tab: Option<u64>,
    pub reset_call_requested: bool,
    /// Всплывающая панель реакций: для какого сообщения открыта и где.
    pub reactions: crate::voxy_ui::components::PopupHost<MessageId>,
    pub reactions_panel: message_feed::reactions::ReactionsPanel,
    /// Не раскладывать сообщения вне экрана (по измеренной высоте). Выключается в тестах.
    pub cull_offscreen: bool,
    /// Ширина переноса пузыря для ленты, которая рисуется сейчас (ставит `draw_message_feed`);
    /// 0 — не задана, берётся по доступной ширине.
    pub feed_bubble_w: f32,
    /// Rect лент открытых чатов за последний кадр (инжект целевого скролла конкретной ленты).
    /// Счётчик отрисованных лент за текущий кадр (индекс в `bench_scroll_offsets` для этой ленты).
    /// Сбрасывается раз за кадр в `draw_message_feed` по `cumulative_frame_nr`.
    pub feed_draw_count: u32,
    /// Программный скролл ползунка каждой ленты (bench: «листаются N чатов разом» — реальный
    /// `vertical_scroll_offset` каждой ленты, не глобальный delta). По одному f32 на панель-лента.
    pub bench_scroll_offsets: Vec<f32>,
    /// Номер кадра, для которого уже сброшен `feed_draw_count` (сброс раз за кадр, не на панель).
    pub last_feed_frame: u64,
    /// Ширина левого списка (чаты/серверы), px; меняется перетаскиванием разделителя.
    pub list_width: f32,
    /// Прошлый кадр был в узком режиме (< 480 px): по переходу «широкий → узкий» открываем
    /// уже выбранный чат вместо списка.
    pub was_narrow: bool,
    /// Ручка перетаскивания всего компонента: пустое место шапки («Чаты + поиск»; в узком режиме
    /// — шапки диалога). Создаётся под элементами шапки и забирается `ChatsBehavior`.
    pub list_header_handle: Option<Response>,
    /// Ручка перетаскивания шапки чата (внутри `ThreadBehavior`): тянет сам чат.
    pub dialog_header_handle: Option<Response>,
    /// Чат рисуется «плоско»: без собственной карточки (его рисует dock). Ставит `ThreadBehavior`.
    pub dialog_flat: bool,
    /// Чат, который `ChatsBehavior` видел во встроенном слоте в прошлый кадр; по расхождению с
    /// текущим жильцом отличаем изменение со стороны дока (drop, вынос) от выбора в списке.
    pub chat_slot_seen: Option<u64>,
}

impl Default for ChatsScreenState {
    fn default() -> Self {
        Self {
            active_filter: ChatTab::All,
            active_nav: BottomNavTab::Chats,
            selected_chat_id: None,
            main_chats_selected_id: None,
            narrow_dialog_open: false,
            attach_menu_open: false,
            attach_menu_chat_id: None,
            staged_files: Vec::new(),
            draft_message: String::new(),
            playing_voice_msg_id: None,
            open_settings_requested: false,
            requested_search_context: None,
            open_group_profile_id: None,
            start_call_for_chat: None,
            start_server_call: None,
            open_call_screen_requested: false,
            has_visible_typing: false,
            open_chat_from_mention: None,
            open_chat_in_tab: None,
            reset_call_requested: false,
            reactions: Default::default(),
            reactions_panel: Default::default(),
            cull_offscreen: true,
            feed_bubble_w: 0.0,
            feed_draw_count: 0,
            bench_scroll_offsets: Vec::new(),
            last_feed_frame: u64::MAX,
            list_width: LIST_DEFAULT_W,
            was_narrow: false,
            list_header_handle: None,
            dialog_header_handle: None,
            dialog_flat: false,
            chat_slot_seen: None,
        }
    }
}

pub fn show_chats_screen(ui: &mut Ui, dock: &mut ChatDockAdapter<'_>) {
    voxy_common::alloc_scope!("chat::screen");
    let theme = VoxyTheme::current(ui);
    let mut servers = false;
    let mut collapsed = false;
    let mut narrow_dialog = false;
    let mut list_pref = LIST_DEFAULT_W;
    // Рамку и отступы рисует dock (карточка), поэтому ширина содержимого — вся доступная.
    let is_narrow = ui.available_width() < 480.0;
    dock.with_state(ui, None, |_, state, dm| {
        list_pref = state.list_width;
        state.selected_chat_id = state.main_chats_selected_id;
        servers = state.active_nav == BottomNavTab::Servers;
        if is_narrow && !state.was_narrow {
            // Окно сузилось: если чат (канал) уже выбран, показываем его, а не просим выбрать
            // заново. «Назад» по-прежнему возвращает к списку.
            let has_selection = if servers {
                dm.server().selected_server_channel_id.is_some()
            } else {
                state.main_chats_selected_id.is_some()
            };
            if has_selection {
                state.narrow_dialog_open = true;
            }
        }
        state.was_narrow = is_narrow;
        collapsed = dm.server().server_list_collapsed;
        narrow_dialog = state.narrow_dialog_open;
    });
    ui.set_clip_rect(ui.max_rect());
    {
            let total_w = ui.available_width();
            let avail_h = ui.available_height().max(120.0);
            ui.allocate_ui_with_layout(
                Vec2::new(total_w, avail_h),
                Layout::left_to_right(Align::TOP),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.allocate_ui_with_layout(
                        Vec2::new(total_w, avail_h),
                        Layout::left_to_right(Align::TOP),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            if total_w >= 480.0 {
                                let max_list = (total_w - LIST_MIN_DIALOG_W - LIST_HANDLE_W)
                                    .clamp(LIST_MIN_W, LIST_MAX_W);
                                let list_w = list_pref.clamp(LIST_MIN_W, max_list);
                                let dialog_w =
                                    (total_w - list_w - LIST_HANDLE_W).max(LIST_MIN_DIALOG_W);
                                ui.spacing_mut().item_spacing.x = 0.0;
                                ui.allocate_ui_with_layout(
                                    Vec2::new(list_w, avail_h),
                                    Layout::top_down(Align::Min),
                                    |ui| dock.show_list(ui, &theme, servers, false),
                                );
                                let (handle, resp) = ui.allocate_exact_size(
                                    Vec2::new(LIST_HANDLE_W, avail_h),
                                    Sense::drag(),
                                );
                                if resp.hovered() || resp.dragged() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                                }
                                if resp.dragged() {
                                    let w = (list_w + resp.drag_delta().x)
                                        .clamp(LIST_MIN_W, max_list);
                                    dock.with_state(ui, None, |_, state, _| state.list_width = w);
                                }
                                if resp.hovered() || resp.dragged() {
                                    let color = if resp.dragged() {
                                        theme.accent
                                    } else {
                                        theme.border_subtle
                                    };
                                    ui.painter().rect_filled(
                                        Rect::from_center_size(
                                            handle.center(),
                                            Vec2::new(2.0, (avail_h * 0.5).min(160.0)),
                                        ),
                                        egui::CornerRadius::same(1),
                                        color,
                                    );
                                }
                                ui.allocate_ui_with_layout(
                                    Vec2::new(dialog_w, avail_h),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        if servers {
                                            dock.with_state(ui, None, |ui, state, dm| {
                                                columns::show_server_channel_dialog_column(
                                                    ui, state, dm, &theme, false,
                                                );
                                            });
                                        } else {
                                            // Чат живёт во вложенной панели: его можно вынести
                                            // за шапку, а область занимает всю высоту справа.
                                            let rect = ui.available_rect_before_wrap();
                                            dock.show_dialog_slot(ui, rect);
                                        }
                                    },
                                );
                            } else if narrow_dialog {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(total_w, avail_h),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        dock.with_state(ui, None, |ui, state, dm| {
                                            if state.active_nav == BottomNavTab::Servers {
                                                columns::show_server_channel_dialog_column(
                                                    ui, state, dm, &theme, true,
                                                );
                                            } else {
                                                columns::show_active_dialog_column(
                                                    ui, state, dm, &theme, true,
                                                );
                                            }
                                        })
                                    },
                                );
                            } else {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(total_w, avail_h),
                                    Layout::top_down(Align::Min),
                                    |ui| dock.show_list(ui, &theme, servers, true),
                                );
                            }
                        },
                    );
                },
            );
    }
}

pub fn show_single_chat_thread_screen(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    chat_id: u64,
) {
    let theme = VoxyTheme::current(ui);
    let _ = dm.ui().green_outline_chat_id;
    let prev_selected_chat_id = state.selected_chat_id;
    state.selected_chat_id = Some(chat_id);

    // Рамку и отступы рисует dock (карточка) либо слот хозяина.
    ui.set_clip_rect(ui.max_rect());
    let avail = ui.available_size();
    ui.allocate_ui_with_layout(
        Vec2::new(avail.x, avail.y.max(120.0)),
        Layout::top_down(Align::Min),
        |ui| columns::show_active_dialog_column(ui, state, dm, &theme, false),
    );
    state.selected_chat_id = prev_selected_chat_id;
}
