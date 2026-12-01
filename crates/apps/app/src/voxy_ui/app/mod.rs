//! Application logic — VoxyApp, AppState, DockRenderer.
//!
//! This module owns the eframe::App implementation, the application state
//! (AppState, PreferencesState, CommandPaletteState), and the
//! ComponentRenderer impl (DockRenderer) that maps ComponentKind → screen.
//!
//! The dock module (voxy_ui::dock) is a pure UI library: it knows about
//! DockTree, Component, DragState, and the ComponentRenderer trait — but
//! NOT about AppState, MediaController, or any screen.

use rustc_hash::FxHashMap;

use egui::{Align, CornerRadius, Frame, Key, Layout, Margin, RichText, Sense, Stroke, Vec2};

#[cfg(debug_assertions)]
use crate::alloc;
use crate::media::MediaController;
use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{
    CallBannerAction, PresenceStatus, VoxyButton, VoxyPillSlider, VoxyTextInput, voxy_call_banner,
    voxy_empty_state, voxy_kbd, voxy_presence_avatar, voxy_status_tag, voxy_switch, voxy_tree_item,
    voxy_unread_badge,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::voxy_ui::screens::camera::CameraUiState;
use crate::voxy_ui::screens::chat_screen::{
    ChatsScreenState, show_chats_screen, show_single_chat_thread_screen,
};
#[cfg(target_os = "linux")]
use crate::voxy_ui::screens::screen::ScreenUiState;
use crate::voxy_ui::screens::ui_kit::{GuidelinePage, UiKitState};
use crate::voxy_ui::screens::voice::VoiceUiState;
use crate::voxy_ui::screens::{
    show_group_profile_screen, show_loading_screen, show_login_screen, show_notifications_screen,
    show_profile_screen, show_register_screen, show_two_factor_screen,
};
use crate::voxy_ui::{AppScreen, DataManager, ScreenNavAction, SearchContext};
use crate::voxy_ui::{ThemePreset, VoxyTheme};

use crate::voxy_ui::dock::context::{PopupKind, TabContext, TabId};
use crate::voxy_ui::dock::node::{Component, ComponentKind, DisplayMode, SurfaceKey};
use crate::voxy_ui::dock::tab_manager::{TabAction, TabEvent, TabManager};

use crate::voxy_ui::dock::{DockArea, DockCallbacks, DockTree, DragState};

mod popups;

// ---------------------------------------------------------------------------
// AppState — перенесено из docked.rs без изменений
// ---------------------------------------------------------------------------

pub(crate) struct AppState {
    pub(crate) data: DataManager,
    pub(crate) auth_screen: AppScreen,
    pub(crate) search_drawer_open: bool,
    pub(crate) show_floating_window: bool,
    pub(crate) show_guideline_overlay: bool,
    pub(crate) active_theme: ThemePreset,
    pub(crate) prefs: PreferencesState,
    pub(crate) cmd_palette: CommandPaletteState,
    pub(crate) chats: ChatsScreenState,
    pub(crate) voice: VoiceUiState,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) camera: CameraUiState,
    #[cfg(target_os = "linux")]
    pub(crate) screen: ScreenUiState,
    pub(crate) ui_kit: UiKitState,
    pub(crate) pending_nav: Option<ScreenNavAction>,
    pub(crate) top_bar_visible_until: f64,
    /// Активная вложенная поверхность (для совместимости — теперь это просто путь в дереве)
    pub(crate) active_surface: Option<SurfaceKey>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            data: DataManager::default(),
            auth_screen: AppScreen::Login,
            search_drawer_open: false,
            show_floating_window: false,
            show_guideline_overlay: false,
            active_theme: ThemePreset::Espresso,
            prefs: PreferencesState::default(),
            cmd_palette: CommandPaletteState::default(),
            chats: ChatsScreenState::default(),
            voice: VoiceUiState::default(),
            #[cfg(not(target_arch = "wasm32"))]
            camera: CameraUiState::new(),
            #[cfg(target_os = "linux")]
            screen: ScreenUiState::new(),
            ui_kit: UiKitState::default(),
            pending_nav: None,
            top_bar_visible_until: 0.0,
            active_surface: None,
        }
    }
}

pub(crate) struct PreferencesState {
    open: bool,
    section: usize,
    input_device: usize,
    input_volume: f32,
    noise_suppression: bool,
    stereo_hifi: bool,
    hw_accel: bool,
}

impl Default for PreferencesState {
    fn default() -> Self {
        Self {
            open: false,
            section: 1,
            input_device: 0,
            input_volume: 80.0,
            noise_suppression: true,
            stereo_hifi: true,
            hw_accel: true,
        }
    }
}

pub(crate) struct CommandPaletteState {
    open: bool,
    query: String,
}

impl Default for CommandPaletteState {
    fn default() -> Self {
        Self {
            open: false,
            query: String::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// DockRenderer — рендерит содержимое компонентов (без egui_dock::TabViewer)
// ---------------------------------------------------------------------------

pub struct DockRenderer<'a> {
    pub(crate) state: &'a mut AppState,
    pub(crate) media: &'a mut MediaController,
}

impl<'a> crate::voxy_ui::dock::area::ComponentRenderer for DockRenderer<'a> {
    fn render_component(
        &mut self,
        ui: &mut egui::Ui,
        component: &mut crate::voxy_ui::dock::node::Component,
    ) {
        self.render_component_content(ui, component);
    }
}

impl<'a> DockRenderer<'a> {
    /// Рендер содержимого компонента внутри заданного rect.
    pub fn render_component_content(&mut self, ui: &mut egui::Ui, component: &mut Component) {
        crate::alloc_scope!("app::render_component");
        match &component.kind {
            ComponentKind::Chats => {
                show_chats_screen(ui, &mut self.state.chats, &mut self.state.data);
                Self::collect_chat_events(self.state);
            }
            ComponentKind::ChatThread(chat_id) => {
                show_single_chat_thread_screen(
                    ui,
                    &mut self.state.chats,
                    &mut self.state.data,
                    *chat_id,
                );
                Self::collect_chat_events(self.state);
            }
            ComponentKind::Notifications => {
                if let Some(act) = show_notifications_screen(ui, &mut self.state.data) {
                    self.state.pending_nav = Some(act);
                }
            }
            ComponentKind::Profile => {
                if let Some(act) = show_profile_screen(ui, &mut self.state.data) {
                    self.state.pending_nav = Some(act);
                }
            }
            ComponentKind::GroupProfile(chat_id) => {
                if let Some(act) = show_group_profile_screen(ui, &mut self.state.data, *chat_id) {
                    self.state.pending_nav = Some(act);
                }
            }
            ComponentKind::Voice => {
                self.state.voice.ui(
                    ui,
                    self.media,
                    &mut self.state.data,
                    #[cfg(not(target_arch = "wasm32"))]
                    &mut self.state.camera,
                );
                if let Some(act) = self.state.voice.pending_nav.take() {
                    self.state.pending_nav = Some(act);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            ComponentKind::Camera => self.state.camera.ui(ui, self.media),
            #[cfg(target_os = "linux")]
            ComponentKind::Screen => self.state.screen.ui(ui, self.media),
            #[cfg(target_os = "linux")]
            ComponentKind::Screen => {
                ui.label("Экран не поддерживается на этой платформе");
            }
            ComponentKind::UiKit => self.state.ui_kit.ui(ui),
            ComponentKind::MediaPlayer { chat_id } => {
                self.render_player(ui, *chat_id);
            }
            ComponentKind::Container { title } => {
                ui.vertical(|ui| {
                    ui.label(format!("Контейнер: {title}"));
                    ui.label("(перетащите сюда другой компонент, чтобы встроить)");
                    // Пустой контейнер — принимает drop
                    let drop_rect = ui.available_rect_before_wrap().shrink(8.0);
                    ui.painter().rect_filled(
                        drop_rect,
                        4,
                        egui::Color32::from_rgba_unmultiplied(40, 40, 60, 100),
                    );
                    ui.painter().text(
                        drop_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Drop zone",
                        egui::FontId::proportional(14.0),
                        egui::Color32::from_rgb(140, 140, 170),
                    );
                });
            }
        }
    }

    /// Рендер плеера — кликабельный, но не работающий (имитация).
    fn render_player(&mut self, ui: &mut egui::Ui, _chat_id: Option<u64>) {
        ui.vertical(|ui| {
            ui.heading("Плеер");
            ui.add_space(8.0);

            // Имитация видео-области
            let video_rect = ui.available_rect_before_wrap().shrink(8.0);
            ui.painter()
                .rect_filled(video_rect, 8, egui::Color32::from_rgb(20, 20, 28));
            ui.painter().text(
                video_rect.center(),
                egui::Align2::CENTER_CENTER,
                "▶  Видео (имитация)",
                egui::FontId::proportional(16.0),
                egui::Color32::from_rgb(180, 180, 200),
            );

            ui.add_space(8.0);

            // Кнопки управления — кликабельные, но без действия
            ui.horizontal(|ui| {
                if ui.button("⏮").clicked() {
                    // имитация — ничего не делаем
                }
                if ui.button("⏯").clicked() {
                    // имитация
                }
                if ui.button("⏭").clicked() {
                    // имитация
                }
            });

            ui.add_space(4.0);

            // Прогресс-бар (имитация)
            let progress = 0.42;
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                let bar_rect = ui.available_rect_before_wrap().shrink(8.0);
                let bar_h = 8.0;
                let bar = egui::Rect::from_min_size(
                    bar_rect.min,
                    egui::Vec2::new(bar_rect.width(), bar_h),
                );
                ui.painter()
                    .rect_filled(bar, 4, egui::Color32::from_rgb(60, 60, 80));
                let filled = egui::Rect::from_min_size(
                    bar.min,
                    egui::Vec2::new(bar.width() * progress, bar_h),
                );
                ui.painter()
                    .rect_filled(filled, 4, egui::Color32::from_rgb(120, 120, 200));
            });

            ui.add_space(4.0);
            ui.label("Перетащите меня в другой контейнер");
        });
    }

    pub(crate) fn collect_chat_events(state: &mut AppState) {
        if state.chats.open_settings_requested {
            state.chats.open_settings_requested = false;
            state.prefs.open = true;
        }
        if let Some(ctx) = state.chats.requested_search_context.take() {
            state.data.set_search_context(ctx);
            state.search_drawer_open = true;
        }
        if let Some(gid) = state.chats.open_group_profile_id.take() {
            state.pending_nav = Some(ScreenNavAction::OpenGroupProfile(gid));
        }
        if let Some((cid, title)) = state.chats.start_call_for_chat.take() {
            state.pending_nav = Some(ScreenNavAction::StartCall {
                chat_id: cid,
                title,
            });
        }
        if let Some((ch_id, title)) = state.chats.start_server_call.take() {
            state.pending_nav = Some(ScreenNavAction::StartServerCall {
                channel_id: ch_id,
                title,
            });
        }
        if state.chats.open_call_screen_requested {
            state.chats.open_call_screen_requested = false;
            state.data.set_call_overlay_over_chat(false);
            state.pending_nav = Some(ScreenNavAction::OpenScreen(AppScreen::Voice));
        }
        if state.chats.reset_call_requested {
            state.chats.reset_call_requested = false;
            state.pending_nav = Some(ScreenNavAction::CloseScreen(AppScreen::Voice));
        }
        if let Some(cid) = state.chats.open_chat_from_mention.take() {
            state.pending_nav = Some(ScreenNavAction::OpenChat(cid));
        }
    }
}

// ---------------------------------------------------------------------------
// VoxyApp — перенесено из docked.rs (struct, new, open_*, process_*)
// ---------------------------------------------------------------------------

/// Auto-advance demo mode that walks through the same screens the headless
/// alloc benchmark measures, but in the real GUI so you can watch the app.
///
/// Enable with `--demo-screens` on the command line.
/// The app will cycle through 8 scenarios, spending ~3 seconds on each.
#[cfg(any(debug_assertions, test))]
pub(crate) const BENCH_SCENARIO_COUNT: usize = 8;

#[cfg(any(debug_assertions, test))]
pub(crate) fn bench_scenario_label(idx: usize) -> &'static str {
    match idx {
        0 => "логин",
        1 => "регистрация",
        2 => "тотп",
        3 => "главный (без чата)",
        4 => "открытый чат",
        5 => "открыты 2 чата (split)",
        6 => "открыты 2 чата (вкладки)",
        7 => "открыты 2 чата (вертикальный split)",
        _ => "?",
    }
}

#[cfg(debug_assertions)]
pub struct BenchAllocState {
    /// Current scenario index (0..BENCH_SCENARIO_COUNT).
    pub idx: usize,
    /// Frames spent on the current scenario so far.
    pub frames_on_scenario: usize,
    /// Whether demo mode is active.
    pub active: bool,
    /// Accumulated per-frame alloc counts for the current scenario.
    pub frame_allocs: Vec<u64>,
    pub frame_bytes: Vec<u64>,
    /// Top scopes from the last frame.
    pub last_top: [crate::alloc::tracker::ScopeStat; 3],
    pub last_top_len: usize,
    /// Snapshot before the current frame.
    pub before: Option<crate::alloc::tracker::AllocSnapshot>,
    /// Set by the "Next scenario" button; applied in tick_logic.
    pub manual_advance: bool,
}

#[cfg(debug_assertions)]
impl Default for BenchAllocState {
    fn default() -> Self {
        Self {
            idx: 0,
            frames_on_scenario: 0,
            active: false,
            frame_allocs: Vec::with_capacity(256),
            frame_bytes: Vec::with_capacity(256),
            last_top: [crate::alloc::tracker::ScopeStat { name: "", count: 0, bytes: 0 }; 3],
            last_top_len: 0,
            before: None,
            manual_advance: false,
        }
    }
}

#[cfg(debug_assertions)]
impl BenchAllocState {
    /// Call at the start of each frame.
    pub fn begin_frame(&mut self) {
        if !self.active {
            return;
        }
        self.before = Some(crate::alloc::tracker::thread_snapshot());
        let mut dummy = [crate::alloc::tracker::ScopeStat { name: "", count: 0, bytes: 0 }; 1];
        let _ = crate::alloc::tracker::take_frame_top_scopes(&mut dummy);
    }

    /// Call at the end of each frame. Returns true if scenario changed.
    pub fn end_frame(&mut self) -> bool {
        if !self.active {
            return false;
        }
        let after = crate::alloc::tracker::thread_snapshot();
        if let Some(before) = self.before.take() {
            // Skip first 5 warm-up frames of each scenario
            if self.frames_on_scenario >= 5 {
                self.frame_allocs.push(after.count.saturating_sub(before.count));
                self.frame_bytes.push(after.bytes.saturating_sub(before.bytes));
            }
        }
        let mut top = [crate::alloc::tracker::ScopeStat { name: "", count: 0, bytes: 0 }; 3];
        self.last_top_len = crate::alloc::tracker::take_frame_top_scopes(&mut top);
        self.last_top = top;

        const FRAMES_PER_SCENARIO: usize = 225; // ~3 sec at 75 FPS
        self.frames_on_scenario += 1;
        if self.frames_on_scenario >= FRAMES_PER_SCENARIO {
            // Only set the flag; the actual advance happens at the start of the next tick_logic
            self.manual_advance = true;
            return true;
        }
        false
    }

    pub(crate) fn advance_scenario(&mut self) {
        self.idx = (self.idx + 1) % BENCH_SCENARIO_COUNT;
        self.frames_on_scenario = 0;
        self.frame_allocs.clear();
        self.frame_bytes.clear();
    }

    pub fn current_label(&self) -> &'static str {
        bench_scenario_label(self.idx)
    }

    pub fn report(&self) -> Option<BenchReport> {
        if self.frame_allocs.is_empty() {
            return None;
        }
        let total_allocs: u64 = self.frame_allocs.iter().sum();
        let total_bytes: u64 = self.frame_bytes.iter().sum();
        let n = self.frame_allocs.len() as u64;
        let avg_frame_allocs = total_allocs / n;
        let avg_frame_bytes = total_bytes / n;
        let peak = self.frame_allocs.iter().copied().max().unwrap_or(0);
        let fps = 75.0;
        let avg_ms = 1000.0 / fps;
        let allocs_per_sec = avg_frame_allocs as f64 * fps;
        let kb_per_sec = (avg_frame_bytes as f64 / 1024.0) * fps;
        Some(BenchReport {
            label: self.current_label(),
            fps,
            avg_ms,
            allocs_per_sec,
            kb_per_sec,
            avg_frame_allocs,
            avg_frame_bytes,
            peak_frame_allocs: peak,
            top_scopes: self.last_top,
            top_len: self.last_top_len,
        })
    }
}

pub struct BenchReport {
    pub label: &'static str,
    pub fps: f64,
    pub avg_ms: f64,
    pub allocs_per_sec: f64,
    pub kb_per_sec: f64,
    pub avg_frame_allocs: u64,
    pub avg_frame_bytes: u64,
    pub peak_frame_allocs: u64,
    pub top_scopes: [crate::alloc::tracker::ScopeStat; 3],
    pub top_len: usize,
}

/// Apply the scenario state to the app (used by both GUI `--demo-screens` and headless test).
#[cfg(any(debug_assertions, test))]
pub(crate) fn apply_bench_scenario(app: &mut VoxyApp, idx: usize) {
    use crate::voxy_ui::dock::tree::Node;

    let chat1_id = app.state.data.chats().chats.first().map(|c| c.id).unwrap_or(1);
    let chat2_id = app.state.data.chats().chats.get(1).map(|c| c.id).unwrap_or(2);

    match idx {
        0 => {
            app.state.data.set_logged_in(false);
            app.state.auth_screen = AppScreen::Login;
        }
        1 => {
            app.state.data.set_logged_in(false);
            app.state.auth_screen = AppScreen::Register;
        }
        2 => {
            app.state.data.set_logged_in(false);
            app.state.auth_screen = AppScreen::TwoFactor;
        }
        3 => {
            app.state.data.set_logged_in(true);
            app.state.chats.main_chats_selected_id = None;
            app.state.chats.selected_chat_id = None;
            app.dock = DockTree::new(vec![Component::new(ComponentKind::Chats)]);
        }
        4 => {
            app.state.data.set_logged_in(true);
            app.state.data.select_chat(chat1_id);
            app.state.chats.main_chats_selected_id = Some(chat1_id);
            app.state.chats.selected_chat_id = Some(chat1_id);
            app.state.data.ui().green_outline_chat_id = Some(chat1_id);
            app.dock = DockTree::new(vec![Component::new(ComponentKind::Chats)]);
        }
        5 => {
            // База: главный экран с выбранным chat1 слева + chat2 в правом сплите
            app.state.data.set_logged_in(true);
            app.state.data.select_chat(chat1_id);
            app.state.chats.main_chats_selected_id = Some(chat1_id);
            app.state.chats.selected_chat_id = Some(chat1_id);
            app.dock = DockTree::new(vec![Component::new(ComponentKind::Chats)]);
            app.open_chat_thread(chat2_id, 1440.0);
        }
        6 => {
                    // [главный с чатом] | [вкладки(чат1, чат2)]
                    app.state.data.set_logged_in(true);
                    app.state.data.select_chat(chat1_id);
                    app.state.chats.main_chats_selected_id = Some(chat1_id);
                    app.state.chats.selected_chat_id = Some(chat1_id);
                    app.state.data.ui().green_outline_chat_id = Some(chat1_id);

                    let right_tabs = Node::Stack {
                                    children: vec![
                                        Component::new(ComponentKind::ChatThread(chat1_id)),
                                        Component::new(ComponentKind::ChatThread(chat2_id)),
                                    ],
                                    active: 1,
                                    ratio: 0.5,
                                };

                    let root = Node::Split {
                        horizontal: true,
                        children: vec![
                            Node::leaf(Component::new(ComponentKind::Chats)),
                            right_tabs,
                        ],
                        ratios: vec![0.5],
                    };

                    app.dock = DockTree::new(vec![Component::new(ComponentKind::Chats)]);
                    app.dock.main = root;
                }
                7 => {
                    // [главный с чатом] | [чат1 / чат2] (вертикальный split справа)
                    app.state.data.set_logged_in(true);
                    app.state.data.select_chat(chat1_id);
                    app.state.chats.main_chats_selected_id = Some(chat1_id);
                    app.state.chats.selected_chat_id = Some(chat1_id);
                    app.state.data.ui().green_outline_chat_id = Some(chat1_id);

                    let right_vertical_split = Node::Split {
                        horizontal: false,
                        children: vec![
                            Node::leaf(Component::new(ComponentKind::ChatThread(chat1_id))),
                            Node::leaf(Component::new(ComponentKind::ChatThread(chat2_id))),
                        ],
                        ratios: vec![0.5],
                    };

                    let root = Node::Split {
                        horizontal: true,
                        children: vec![
                            Node::leaf(Component::new(ComponentKind::Chats)),
                            right_vertical_split,
                        ],
                        ratios: vec![0.5],
                    };

                    app.dock = DockTree::new(vec![Component::new(ComponentKind::Chats)]);
                    app.dock.main = root;
                }
        _ => {}
    }
}

pub struct VoxyApp {
    pub(crate) state: AppState,
    pub(crate) dock: DockTree,
    pub(crate) media: MediaController,
    pub(crate) tab_manager: TabManager,
    pub(crate) drag: DragState,
    #[cfg(debug_assertions)]
    pub(crate) alloc_hud: alloc::hud::AllocHudState,
    #[cfg(debug_assertions)]
    pub(crate) bench_alloc: Option<BenchAllocState>,
}

fn remove_all_voice_tabs(dock: &mut DockTree) {
    dock.remove_kind(&ComponentKind::Voice);
}

impl VoxyApp {
    pub fn new(cc: &eframe::CreationContext, address: String) -> Self {
        Self::new_with_ctx(&cc.egui_ctx, address)
    }

    pub(crate) fn new_with_ctx(ctx: &egui::Context, address: String) -> Self {
        let mut state = AppState::new();
        state.voice.address = address.clone();

        let initial = vec![Component::new(ComponentKind::Chats)];
        let dock = DockTree::new(initial.clone());
        let tab_manager = TabManager::new(initial);
        let drag = DragState::default();

        ThemePreset::Espresso.build().install(ctx);

        #[cfg(debug_assertions)]
        let demo_active = std::env::args().any(|a| a == "--demo-screens")
            || std::env::var("VOXY_DEMO_SCREENS").is_ok();

        let mut app = Self {
            state,
            dock,
            media: MediaController::spawn(address),
            tab_manager,
            drag,
            #[cfg(debug_assertions)]
            alloc_hud: crate::alloc::hud::AllocHudState::default(),
            #[cfg(debug_assertions)]
            bench_alloc: if demo_active {
                let mut b = BenchAllocState::default();
                b.active = true;
                Some(b)
            } else {
                None
            },
        };

        #[cfg(debug_assertions)]
        if demo_active {
            app.alloc_hud.set_visible(false);
            apply_bench_scenario(&mut app, 0);
        }

        app
    }

    pub(crate) fn tick_logic(&mut self, ctx: &egui::Context) {
        #[cfg(debug_assertions)]
        self.alloc_hud.begin_frame(ctx.input(|i| i.time));

        #[cfg(debug_assertions)]
        let bench_idx_to_apply = self.bench_alloc.as_mut().and_then(|b| {
            let next = if b.manual_advance {
                b.manual_advance = false;
                b.advance_scenario();
                Some(b.idx)
            } else {
                None
            };
            b.begin_frame();
            next
        });
        #[cfg(debug_assertions)]
        if let Some(idx) = bench_idx_to_apply {
            apply_bench_scenario(self, idx);
        }

        crate::alloc_scope!("app::logic");

        let (toggle_palette, toggle_prefs, toggle_player) = ctx.input(|i| {
            let cmd = i.modifiers.command || i.modifiers.ctrl;
            (
                cmd && i.key_pressed(Key::K),
                cmd && i.key_pressed(Key::Comma),
                cmd && i.key_pressed(Key::P),
            )
        });
        if toggle_palette && self.state.data.is_logged_in() {
            self.state.cmd_palette.open = !self.state.cmd_palette.open;
            self.state.cmd_palette.query.clear();
        }
        if toggle_prefs && self.state.data.is_logged_in() {
            self.state.prefs.open = !self.state.prefs.open;
        }
        if toggle_player && self.state.data.is_logged_in() {
            self.state.pending_nav = Some(ScreenNavAction::OpenMediaPlayer(None));
        }

        self.media.poll();

        #[cfg(not(target_arch = "wasm32"))]
        self.state.camera.tick(ctx);
        #[cfg(target_os = "linux")]
        self.state.screen.tick(ctx, &mut self.media);

        #[cfg(not(target_arch = "wasm32"))]
        if let Some(stream) = self.media.take_camera_stream() {
            self.state.camera.attach(ctx, stream);
        }

        let has_typing = self.state.data.chats().chats.iter().any(|c| c.is_typing);
        let has_loading =
            !self.state.data.is_logged_in() && self.state.auth_screen == AppScreen::Loading;
        let has_voice_play = self.state.chats.playing_voice_msg_id.is_some();
        let has_video_play = self
            .state
            .data
            .ui()
            .file_preview
            .as_ref()
            .map(|p| matches!(p.kind, crate::voxy_ui::PreviewMediaKind::Video) && p.video_playing)
            .unwrap_or(false);
        let has_call = self.state.data.call_active();
        let now_s = ctx.input(|i| i.time);
        let top_bar_timer = now_s <= self.state.top_bar_visible_until;

        if has_typing
            || has_loading
            || has_voice_play
            || has_video_play
            || has_call
            || top_bar_timer
        {
            ctx.request_repaint();
        }
    }

    pub(crate) fn draw_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (screen_w, now_secs, hover_top_y) = ui.input(|i| {
            let w = i.raw.screen_rect.map(|r| r.width()).unwrap_or(1280.0);
            let t = i.time;
            let hy = i.pointer.hover_pos().map(|p| p.y).unwrap_or(9999.0);
            (w, t, hy)
        });

        if !self.state.data.is_logged_in() {
            let bg_col = crate::voxy_ui::theme::VoxyTheme::current(ui).bg_canvas;
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(bg_col)
                        .inner_margin(egui::Margin::ZERO),
                )
                .show(ui, |ui| {
                    ui.set_clip_rect(ui.max_rect());
                    let nav = match self.state.auth_screen {
                        AppScreen::TwoFactor => show_two_factor_screen(ui, &mut self.state.data),
                        AppScreen::Register => show_register_screen(ui, &mut self.state.data),
                        AppScreen::Loading => show_loading_screen(ui, &mut self.state.data),
                        _ => show_login_screen(ui, &mut self.state.data),
                    };
                    if let Some(act) = nav {
                        match act {
                            ScreenNavAction::OpenScreen(AppScreen::Chats) => {
                                self.state.data.set_logged_in(true);
                                self.dock.add_to_main(Component::new(ComponentKind::Chats));
                            }
                            ScreenNavAction::OpenScreen(next_auth) => {
                                self.state.auth_screen = next_auth;
                            }
                            _ => {}
                        }
                    }
                });

            #[cfg(debug_assertions)]
            self.alloc_hud.end_frame_and_draw(&ctx, now_secs);

            #[cfg(debug_assertions)]
            if let Some(bench) = &mut self.bench_alloc {
                bench.end_frame();
                self.draw_bench_overlay(ui);
            }
            return;
        }

        if self.state.data.close_voice_tab_requested() {
            self.state.data.set_close_voice_tab_requested(false);
            self.state.data.end_call();
            self.media.disconnect_audio();
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.media.disconnect_camera();
                self.state.camera.detach();
            }
            #[cfg(target_os = "linux")]
            self.media.disconnect_screen();
            remove_all_voice_tabs(&mut self.dock);
        }

        let mut requested_theme: Option<ThemePreset> = None;
        let has_modal =
            self.state.prefs.open || self.state.cmd_palette.open || self.state.show_floating_window;

        self.process_pending_nav(screen_w, now_secs);

        {
            let _ = (hover_top_y, now_secs);
            egui::Panel::top("top_menu").show(ui, |ui| {
                ui.add_enabled_ui(!has_modal, |ui| {
                    egui::MenuBar::new().ui(ui, |ui| {
                        ui.menu_button("Файл", |ui| {
                            if ui.add(VoxyButton::new("Настройки (Ctrl+,)")).clicked() {
                                self.state.prefs.open = true;
                                ui.close_kind(egui::UiKind::Menu);
                            }
                            if ui
                                .add(VoxyButton::new("Выйти из аккаунта").danger())
                                .clicked()
                            {
                                self.state.data.logout();
                                self.state.auth_screen = AppScreen::Login;
                                ui.close_kind(egui::UiKind::Menu);
                            }
                        });

                        ui.menu_button("Тема", |ui| {
                            for preset in ThemePreset::ALL {
                                let btn = if self.state.active_theme == preset {
                                    VoxyButton::new(preset.label()).primary()
                                } else {
                                    VoxyButton::new(preset.label())
                                };
                                if ui.add(btn).clicked() {
                                    requested_theme = Some(preset);
                                    ui.close_kind(egui::UiKind::Menu);
                                }
                            }
                        });

                        if ui
                            .add(VoxyButton::new("Команды (Ctrl+K)").small())
                            .clicked()
                        {
                            self.state.cmd_palette.open = !self.state.cmd_palette.open;
                        }

                        let guide_btn = if self.state.show_guideline_overlay {
                            VoxyButton::new("Гайдлайн (На весь экран)")
                                .primary()
                                .small()
                        } else {
                            VoxyButton::new("Гайдлайн").primary().small()
                        };
                        if ui.add(guide_btn).clicked() {
                            self.state.show_guideline_overlay = !self.state.show_guideline_overlay;
                        }

                        if self.state.show_guideline_overlay {
                            for page in GuidelinePage::ALL {
                                let active = self.state.ui_kit.page == page;
                                let b = if active {
                                    VoxyButton::new(page.title()).primary().small()
                                } else {
                                    VoxyButton::new(page.title()).small()
                                };
                                if ui.add(b).clicked() {
                                    self.state.ui_kit.page = page;
                                }
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            voxy_kbd(ui, "Ctrl+K");

                            let unread = self.state.data.ui().unread_notifications_count() as u32;
                            if unread > 0 {
                                voxy_unread_badge(ui, unread, false);
                            }
                            let (bell_r, bell_resp) =
                                ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                            if bell_resp.hovered() {
                                ui.painter().rect_filled(
                                    bell_r,
                                    CornerRadius::same(6),
                                    VoxyTheme::current(ui).bg_hover,
                                );
                            }
                            paint_icon(
                                ui.painter(),
                                bell_r.shrink(4.0),
                                VoxyIcon::Bell,
                                if unread > 0 {
                                    VoxyTheme::current(ui).accent_light
                                } else {
                                    VoxyTheme::current(ui).text_primary
                                },
                            );
                            if bell_resp.clicked() {
                                self.open_singleton_screen(AppScreen::Notifications);
                            }
                        });
                    });

                    if self.media.audio_is_connected() && !self.state.data.call_active() {
                        ui.add_space(4.0);
                        let screen_on = {
                            #[cfg(target_os = "linux")]
                            {
                                self.media.screen_is_connected()
                            }
                            #[cfg(not(target_os = "linux"))]
                            {
                                false
                            }
                        };
                        let camera_on = {
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                self.media.camera_is_connected()
                            }
                            #[cfg(target_arch = "wasm32")]
                            {
                                false
                            }
                        };
                        if let Some(act) = voxy_call_banner(
                            ui,
                            &self.state.voice.selected_channel,
                            "LIVE",
                            self.state.data.call().call.mic_muted,
                            camera_on,
                            screen_on,
                        ) {
                            match act {
                                CallBannerAction::ToggleMic => {
                                    self.state.data.toggle_call_mic();
                                }
                                CallBannerAction::ToggleCamera => {
                                    #[cfg(not(target_arch = "wasm32"))]
                                    {
                                        if self.media.camera_is_connected() {
                                            self.media.disconnect_camera();
                                            self.state.camera.detach();
                                        } else {
                                            self.media.request_camera_connect();
                                        }
                                    }
                                }
                                CallBannerAction::ToggleScreen => {
                                    #[cfg(target_os = "linux")]
                                    {
                                        if self.media.screen_is_connected() {
                                            self.media.disconnect_screen();
                                        } else {
                                            self.media.request_screen_connect();
                                        }
                                    }
                                }
                                CallBannerAction::Disconnect => {
                                    self.media.disconnect_audio();
                                    #[cfg(not(target_arch = "wasm32"))]
                                    {
                                        self.media.disconnect_camera();
                                        self.state.camera.detach();
                                    }
                                    #[cfg(target_os = "linux")]
                                    self.media.disconnect_screen();
                                }
                            }
                        }
                    }
                });
            });
        }

        let bg_col = crate::voxy_ui::theme::VoxyTheme::current(ui).bg_canvas;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(bg_col)
                    .inner_margin(egui::Margin::ZERO),
            )
            .show(ui, |ui| {
                ui.set_clip_rect(ui.max_rect());
                if self.state.show_guideline_overlay {
                    self.state.ui_kit.ui(ui);
                    return;
                }

                // --- DOCK-СИСТЕМА (замена egui_dock) ---
                // DockRenderer рендерит реальное содержимое (AppState + MediaController).
                // RefCell для tab_click/drop — чтобы замыкания были Fn, не FnMut.
                use std::cell::RefCell;

                let tab_switch: RefCell<Option<usize>> = RefCell::new(None);
                // Drop: (dragged_component_clone, target_id, edge)
                let drop_requests: RefCell<
                    Vec<(
                        crate::voxy_ui::dock::node::Component,
                        crate::voxy_ui::dock::context::TabId,
                        crate::voxy_ui::dock::node::DropEdge,
                    )>,
                > = RefCell::new(Vec::new());

                let on_tab_click: &dyn Fn(usize) = &|idx| {
                    *tab_switch.borrow_mut() = Some(idx);
                };
                let on_drop: &dyn Fn(
                    &crate::voxy_ui::dock::node::Component,
                    &crate::voxy_ui::dock::node::Component,
                    crate::voxy_ui::dock::node::DropEdge,
                ) = &|dragged, target, edge| {
                    drop_requests
                        .borrow_mut()
                        .push((dragged.clone(), target.id, edge));
                };

                let mut renderer = DockRenderer {
                    state: &mut self.state,
                    media: &mut self.media,
                };
                let callbacks = DockCallbacks {
                    renderer: &mut renderer,
                    on_tab_click,
                    on_drop,
                };
                {
                    let mut dock_area = DockArea::new(&mut self.dock, &mut self.drag, callbacks);
                    dock_area.show_inside(ui);
                }
                // dock_area отпущен — self.dock снова доступен

                // Применить отложенные мутации дерева
                if let Some(idx) = tab_switch.into_inner() {
                    let max_active = self.dock.main.stack_len().saturating_sub(1);
                    if let crate::voxy_ui::dock::tree::Node::Stack { active, .. } =
                        &mut self.dock.main
                    {
                        *active = idx.min(max_active);
                    }
                }
                // Drop: вставить dragged в дерево рядом с target по edge (move, не copy)
                for (dragged_comp, target_id, edge) in drop_requests.into_inner() {
                    if target_id == crate::voxy_ui::dock::context::TabId::NONE {
                        // Drop на пустом месте Split → добавить в root
                        self.dock.add_to_main(dragged_comp);
                    } else {
                        self.dock.move_near(target_id, dragged_comp, edge);
                    }
                }

                // Обработка drag&drop событий
                let actions = self.tab_manager.process_events();
                self.tab_manager.apply_actions(actions);
            });

        if has_modal {
            let full_rect = ui
                .input(|i| i.raw.screen_rect)
                .unwrap_or_else(|| ui.max_rect());
            egui::Area::new(egui::Id::new("voxy_modal_click_blocker"))
                .order(egui::Order::Middle)
                .fixed_pos(full_rect.min)
                .show(&ctx, |ui| {
                    let (r, resp) = ui.allocate_exact_size(full_rect.size(), Sense::click());
                    ui.painter().rect_filled(
                        r,
                        CornerRadius::ZERO,
                        egui::Color32::from_rgba_unmultiplied(8, 7, 6, 185),
                    );
                    if resp.clicked() {
                        self.state.prefs.open = false;
                        self.state.cmd_palette.open = false;
                        self.state.search_drawer_open = false;
                        self.state.show_floating_window = false;
                    }
                });
        }

        if let Some(t) = self.show_preferences_popup(&ctx) {
            requested_theme = Some(t);
        }
        if let Some(t) = self.show_command_palette_popup(&ctx) {
            requested_theme = Some(t);
        }
        if let Some(nav) = self.show_search_popup(&ctx) {
            self.state.pending_nav = Some(nav);
        }
        self.show_media_overlay_window(&ctx);
        crate::voxy_ui::screens::voice::show_user_inspector_window(
            &ctx,
            &mut self.state.data,
            &mut self.state.pending_nav,
        );
        self.show_floating_popup(&ctx);

        self.process_pending_nav(screen_w, now_secs);

        // TabManager: обработка событий после ui()
        let tab_actions = self.tab_manager.process_events();
        self.tab_manager.apply_actions(tab_actions);

        if let Some(preset) = requested_theme {
            self.set_theme(&ctx, preset);
        }

        #[cfg(debug_assertions)]
        self.alloc_hud.end_frame_and_draw(&ctx, now_secs);

        #[cfg(debug_assertions)]
        if self.bench_alloc.is_some() {
            self.draw_bench_overlay(ui);
        }
        #[cfg(debug_assertions)]
        if let Some(bench) = &mut self.bench_alloc {
            bench.end_frame();
        }
    }

    #[cfg(debug_assertions)]
    fn draw_bench_overlay(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx();
        let bench = match &mut self.bench_alloc {
            Some(b) => b,
            None => return,
        };

        egui::Window::new("📊 Bench Alloc")
            .anchor(egui::Align2::LEFT_TOP, egui::vec2(8.0, 8.0))
            .collapsible(false)
            .resizable(false)
            .default_width(380.0)
            .show(ctx, |ui| {
                egui::Grid::new("bench_grid")
                    .num_columns(2)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Scenario:");
                        ui.strong(bench.current_label());
                        ui.end_row();

                        ui.label("Frame:");
                        ui.label(format!(
                            "{}/{}",
                            bench.frames_on_scenario,
                            225
                        ));
                        ui.end_row();

                        if let Some(report) = bench.report() {
                            ui.label("FPS:");
                            ui.label(format!("{:.0}", report.fps));
                            ui.end_row();

                            ui.label("Avg ms:");
                            ui.label(format!("{:.1}", report.avg_ms));
                            ui.end_row();

                            ui.label("Allocs/s:");
                            ui.label(format!("{:.0}", report.allocs_per_sec));
                            ui.end_row();

                            ui.label("KB/s:");
                            ui.label(format!("{:.1}", report.kb_per_sec));
                            ui.end_row();

                            ui.label("Frame allocs:");
                            ui.label(format!(
                                "{} ({}B, peak {})",
                                report.avg_frame_allocs,
                                report.avg_frame_bytes,
                                report.peak_frame_allocs
                            ));
                            ui.end_row();

                            if report.top_len > 0 {
                                ui.label("Top scopes:");
                                let mut text = String::new();
                                for i in 0..report.top_len {
                                    let s = report.top_scopes[i];
                                    if !s.name.is_empty() {
                                        text.push_str(&format!("\n  {} — {} ({}B)", s.name, s.count, s.bytes));
                                    }
                                }
                                ui.label(text.trim().to_string());
                                ui.end_row();
                            }
                        }
                    });

                if ui.button("Next scenario").clicked() {
                    bench.manual_advance = true;
                }
            });
    }

    fn set_theme(&mut self, ctx: &egui::Context, preset: ThemePreset) {
        self.state.active_theme = preset;
        preset.build().install(ctx);
    }

    fn open_singleton_screen(&mut self, screen: AppScreen) {
        self.state.show_guideline_overlay = false;
        match screen {
            AppScreen::Login | AppScreen::TwoFactor | AppScreen::Register | AppScreen::Loading => {
                self.state.data.set_logged_in(false);
                self.state.auth_screen = screen;
            }
            AppScreen::Search => {
                self.state.search_drawer_open = true;
            }
            AppScreen::Servers => {
                self.state.chats.active_nav = crate::voxy_ui::BottomNavTab::Servers;
                self.dock.add_to_main(Component::new(ComponentKind::Chats));
            }
            // Панель звонка — отдельный split справа, а не вкладка рядом с чатами
            AppScreen::Voice => self.open_voice_split(),
            other => {
                let target = Component::from_screen(&other);
                self.dock.add_to_main(target);
            }
        }
    }

    /// Показать панель звонка split-ом (или активировать, если она уже открыта).
    fn open_voice_split(&mut self) {
        self.state.show_guideline_overlay = false;
        self.dock
            .open_as_split(0.6, Component::new(ComponentKind::Voice));
    }

    pub(crate) fn open_chat_thread(&mut self, chat_id: u64, _available_w: f32) {
        self.state.show_guideline_overlay = false;
        self.state.data.select_chat(chat_id);
        self.state.chats.selected_chat_id = Some(chat_id);

        let target = Component::new(ComponentKind::ChatThread(chat_id));

        // Ищем уже открытую вкладку / панель
        if self.dock.find_kind(&target.kind).is_some() {
            self.dock.activate_kind(&target.kind);
            self.state.data.set_green_outline_chat_id(Some(chat_id));
            return;
        }

        // Разбить текущий экран справа, открыв чат в новой панели-сплите
        self.dock.split_main_right(0.5, target);
        self.state.data.set_green_outline_chat_id(Some(chat_id));
    }

    /// Открыть плеер — встроить в embeddable-вкладку или split.
    pub fn open_media_player(&mut self, chat_id: Option<u64>, _available_w: f32) {
        let target_kind = ComponentKind::MediaPlayer { chat_id };

        // Уже открыт?
        if self.dock.find_kind(&target_kind).is_some() {
            return;
        }

        // Проверить, есть ли embeddable вкладка (Chats/ChatThread/Profile/Container)
        let has_embeddable = self.has_embeddable_tab();

        if has_embeddable {
            // Встроить как вкладку в существующий Stack
            self.dock.add_to_main(Component::new(target_kind));
        } else {
            // Split в main (если Leaf) или add_to_main (если Stack/Split)
            self.dock.add_to_main(Component::new(target_kind));
        }
    }

    fn has_embeddable_tab(&self) -> bool {
        // Проверяем main дерево на наличие embeddable компонентов
        self.dock.main_has_embeddable()
    }

    fn process_pending_nav(&mut self, available_w: f32, now_secs: f64) {
        crate::alloc_scope!("app::process_nav");
        let Some(action) = self.state.pending_nav.take() else {
            return;
        };
        match action {
            ScreenNavAction::OpenScreen(screen) => self.open_singleton_screen(screen),
            ScreenNavAction::OpenChat(chat_id) => {
                self.open_chat_thread(chat_id, available_w);
            }
            ScreenNavAction::OpenGroupProfile(chat_id) => {
                self.state.show_guideline_overlay = false;
                self.dock
                    .push_to_main(Component::new(ComponentKind::GroupProfile(chat_id)));
            }
            ScreenNavAction::StartCall { chat_id, title } => {
                self.state.data.call().start_call(chat_id, title, now_secs);
                self.media.request_audio_connect();
                self.open_singleton_screen(AppScreen::Voice);
            }
            ScreenNavAction::OpenMediaPlayer(chat_id) => {
                self.open_media_player(chat_id, available_w);
            }
            ScreenNavAction::StartServerCall { channel_id, title } => {
                let already_in_channel = self.state.data.joined_voice_channel_id()
                    == Some(channel_id)
                    && self.state.data.call_active();
                if !already_in_channel {
                    self.state
                        .data
                        .start_server_call(channel_id, title, now_secs);
                    self.state.data.call().joined_voice_channel_id = Some(channel_id);
                    self.media.request_audio_connect();
                }
                // Панель звонка — split и при новом звонке, и при возврате в канал
                self.open_voice_split();
            }
            ScreenNavAction::OpenPreferences => {
                self.state.data.clear_popup_context();
                self.state.prefs.open = true;
            }
            ScreenNavAction::CloseScreen(screen) => {
                if screen == AppScreen::Voice {
                    self.state.data.end_call();
                    self.media.disconnect_audio();
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        self.media.disconnect_camera();
                        self.state.camera.detach();
                    }
                }
                if screen == AppScreen::Voice {
                    remove_all_voice_tabs(&mut self.dock);
                } else {
                    let target = Component::from_screen(&screen);
                    self.dock.remove_kind(&target.kind);
                }
            }
        }
    }
}

impl eframe::App for VoxyApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick_logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw_ui(ui);
    }
}
