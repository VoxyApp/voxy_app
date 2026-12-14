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

/// Прокрутка одной ленты в замере: двигается каждый кадр на `px_per_frame` (знак — направление),
/// у границы разворачивается, поэтому движение не прекращается (вниз — свежие, вверх — подгрузка
/// истории).
#[cfg(feature = "alloc-profiling")]
#[derive(Clone, Copy, Debug)]
pub struct BenchFeedScroll {
    pub px_per_frame: f32,
    /// Текущее смещение (после последнего кадра); `None` до первого кадра ленты.
    pub offset: Option<f32>,
    /// `true` — у верхней границы разворачивается (ходит туда-сюда по уже загруженному);
    /// `false` — «ныряет» вверх по истории: у верха не разворачивается и ждёт подгрузки.
    pub bounce: bool,
}

#[cfg(feature = "alloc-profiling")]
impl BenchFeedScroll {
    pub fn new(px_per_frame: f32) -> Self {
        Self {
            px_per_frame,
            offset: None,
            bounce: true,
        }
    }

    /// Непрерывно вверх по истории со скоростью `px_per_frame` (по модулю): подгрузка страниц,
    /// сборка окон, вытеснение. Это самый дорогой путь ленты; «туда-сюда» его не трогает.
    pub fn dive(px_per_frame: f32) -> Self {
        Self {
            px_per_frame: -px_per_frame.abs(),
            offset: None,
            bounce: false,
        }
    }

    /// Желаемое смещение на этот кадр без ограничения границами (`None` — оставить как есть).
    pub fn next_offset(&self) -> Option<f32> {
        self.offset.map(|o| o + self.px_per_frame)
    }

    /// Запомнить, куда лента реально встала, и развернуть движение у границы: вниз — когда лента
    /// не доехала до запрошенного (упёрлась в конец), вверх — когда запрошено меньше нуля.
    pub fn observe(&mut self, requested: Option<f32>, actual: f32) {
        if let Some(req) = requested {
            let hit_end = self.px_per_frame > 0.0 && req - actual > 0.5;
            let hit_start = self.bounce && self.px_per_frame < 0.0 && req <= 0.0;
            if hit_end || hit_start {
                self.px_per_frame = -self.px_per_frame;
            }
        }
        self.offset = Some(actual);
    }
}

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
    /// Программная прокрутка лент для замеров (bench): по id чата, поэтому не зависит от порядка
    /// отрисовки и от того, что воспроизведённая из кэша панель ленту не рисует.
    #[cfg(feature = "alloc-profiling")]
    pub bench_scroll: rustc_hash::FxHashMap<u64, BenchFeedScroll>,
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
            #[cfg(feature = "alloc-profiling")]
            bench_scroll: Default::default(),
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

#[cfg(all(test, feature = "alloc-profiling"))]
mod bench_scroll_tests {
    use super::BenchFeedScroll;

    /// Эмулирует ленту высотой 100 px: смещение зажато в [0, 100], первый кадр — «прилипла» к низу.
    fn step(scroll: &mut BenchFeedScroll, max: f32) -> f32 {
        let requested = scroll.next_offset();
        let actual = requested.map_or(max, |r| r.clamp(0.0, max));
        scroll.observe(requested, actual);
        actual
    }

    #[test]
    fn the_feed_bounces_between_both_ends_and_never_stops() {
        let mut scroll = BenchFeedScroll::new(7.0);
        let (mut min_seen, mut max_seen) = (f32::MAX, f32::MIN);
        let mut stalled = 0;
        let mut prev = step(&mut scroll, 100.0);
        for _ in 0..400 {
            let now = step(&mut scroll, 100.0);
            min_seen = min_seen.min(now);
            max_seen = max_seen.max(now);
            if (now - prev).abs() < f32::EPSILON {
                stalled += 1;
            }
            prev = now;
        }
        assert_eq!(min_seen, 0.0, "доезжает до верха (подгрузка истории)");
        assert_eq!(max_seen, 100.0, "возвращается к низу");
        // Остановки допустимы только в момент разворота у границы.
        assert!(stalled <= 6, "лента стоит на месте: {stalled} кадров");
    }

    #[test]
    fn a_dive_keeps_going_up_and_never_bounces_at_the_top() {
        let mut scroll = BenchFeedScroll::dive(10.0);
        let _ = step(&mut scroll, 100.0);
        for _ in 0..50 {
            let _ = step(&mut scroll, 100.0);
        }
        assert_eq!(scroll.offset, Some(0.0), "упёрлась в верх и стоит, ждёт историю");
        assert!(scroll.px_per_frame < 0.0, "направление не меняется");
    }

    #[test]
    fn the_scroll_speed_is_kept_in_both_directions() {
        let mut scroll = BenchFeedScroll::new(24.0);
        let _ = step(&mut scroll, 1000.0);
        for _ in 0..80 {
            let _ = step(&mut scroll, 1000.0);
        }
        assert_eq!(scroll.px_per_frame.abs(), 24.0);
    }
}
