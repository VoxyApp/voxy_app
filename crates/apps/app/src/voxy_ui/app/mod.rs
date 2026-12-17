//! Application logic — VoxyApp, AppState, DockRenderer.

#[cfg(feature = "alloc-profiling")]
pub mod bench;

use egui::{CornerRadius, Key, Sense, Vec2};

use crate::media::MediaController;
#[cfg(feature = "alloc-profiling")]
use crate::voxy_ui::app::bench::BenchAllocState;
use crate::voxy_ui::components::PlayerUiState;
use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{
    CallBannerAction, VoxyButton, voxy_call_banner, voxy_kbd, voxy_unread_badge,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::voxy_ui::screens::camera::CameraUiState;
use crate::voxy_ui::screens::chat_screen::ChatsScreenState;
#[cfg(target_os = "linux")]
use crate::voxy_ui::screens::screen::ScreenUiState;
use crate::voxy_ui::screens::ui_kit::{GuidelinePage, UiKitState};
use crate::voxy_ui::screens::voice::VoiceUiState;
use crate::voxy_ui::screens::{
    show_loading_screen, show_login_screen, show_register_screen, show_two_factor_screen,
};
use crate::voxy_ui::{AppScreen, DataManager, ScreenNavAction};
use crate::voxy_ui::{ThemePreset, VoxyTheme};

use voxy_dock::{
    ComponentRef, ComponentRegistry, DockConfig, DockEvent, DockOp, DockWorld, Edge, Env, Layout,
    Scope, Target, show_dock,
};

mod popups;
pub mod registry;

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
    pub(crate) player: PlayerUiState,
    pub(crate) pending_nav: Option<ScreenNavAction>,
    pub(crate) top_bar_visible_until: f64,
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
            player: PlayerUiState::default(),
            pending_nav: None,
            top_bar_visible_until: 0.0,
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

pub struct DockRenderer<'a> {
    pub(crate) state: &'a mut AppState,
    pub(crate) media: &'a mut MediaController,
}

impl<'a> DockRenderer<'a> {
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
        if let Some(cid) = state
            .chats
            .open_chat_from_mention
            .take()
            .or_else(|| state.chats.open_chat_in_tab.take())
        {
            state.pending_nav = Some(ScreenNavAction::OpenChat(cid));
        }
    }
}

pub struct VoxyApp {
    pub(crate) state: AppState,
    pub(crate) dock: DockWorld,
    pub(crate) registry: ComponentRegistry<registry::AppEnvState<'static>>,
    pub(crate) pending_dock_events: Vec<DockEvent>,
    /// Когда в последний раз писали расхождения кэша панелей (не чаще раза в секунду).
    shadow_last_log: f64,
    pub(crate) media: MediaController,
    #[cfg(not(target_arch = "wasm32"))]
    message_shutdown: Option<crossfire::oneshot::TxOneshot<Result<(), String>>>,

    #[cfg(feature = "alloc-profiling")]
    pub(crate) alloc_hud: voxy_common::components::hud::AllocHudState,
    #[cfg(feature = "alloc-profiling")]
    pub(crate) bench_alloc: Option<BenchAllocState>,
    #[cfg(feature = "alloc-profiling")]
    pub(crate) bench_stats: Option<bench::BenchStats>,
}

fn remove_all_voice_tabs(dock: &mut DockWorld) {
    let voice_ref = ComponentRef::new(registry::COMP_VOICE, 0);
    while dock.find(voice_ref).is_some() {
        if dock
            .apply(DockOp::Close {
                what: Target::Ref(voice_ref),
            })
            .is_err()
        {
            break;
        }
    }
}

impl VoxyApp {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn attach_message_runtime(
        &mut self,
        runtime: crate::message_runtime::MessageRuntime,
        shutdown: crossfire::oneshot::TxOneshot<Result<(), String>>,
    ) {
        self.state.data.attach_message_runtime(runtime);
        self.message_shutdown = Some(shutdown);
    }

    #[cfg(target_arch = "wasm32")]
    pub fn attach_browser_message_runtime(
        &mut self,
        runtime: crate::message_runtime::MessageRuntime,
    ) {
        self.state.data.attach_message_runtime(runtime);
    }

    pub fn new(cc: &eframe::CreationContext, address: String) -> Self {
        Self::new_with_ctx(&cc.egui_ctx, address)
    }

    pub fn new_with_ctx(ctx: &egui::Context, address: String) -> Self {
        let mut state = AppState::new();
        state.voice.address = address.clone();

        let registry = registry::build_registry();
        let caps = registry.caps_table();

        let mut dock = DockWorld::new(DockConfig::default(), caps);
        // Кэш геометрии панелей: по умолчанию `shadow` (рисуем всегда и сверяем с сохранённым,
        // расхождения идут в лог). `VOXY_PANEL_CACHE=on` включает воспроизведение, `off` — выключает.
        dock.set_panel_cache_mode(match std::env::var("VOXY_PANEL_CACHE").as_deref() {
            Ok("on") => voxy_dock::PanelCacheMode::On,
            Ok("off") => voxy_dock::PanelCacheMode::Off,
            _ => voxy_dock::PanelCacheMode::Shadow,
        });
        let _ = dock.root().tab(ComponentRef::new(registry::COMP_CHATS, 0));

        ThemePreset::Espresso.build().install(ctx);

        #[cfg(feature = "alloc-profiling")]
        let demo_active = std::env::args().any(|a| a == "--demo-screens")
            || std::env::var("VOXY_DEMO_SCREENS").is_ok();

        let mut app = Self {
            state,
            dock,
            registry,
            shadow_last_log: f64::NEG_INFINITY,
            pending_dock_events: Vec::new(),
            media: MediaController::spawn(address),
            #[cfg(not(target_arch = "wasm32"))]
            message_shutdown: None,

            #[cfg(feature = "alloc-profiling")]
            alloc_hud: voxy_common::components::hud::AllocHudState::default(),
            #[cfg(feature = "alloc-profiling")]
            bench_alloc: if demo_active {
                let mut b = BenchAllocState::default();
                b.active = true;
                Some(b)
            } else {
                None
            },
            #[cfg(feature = "alloc-profiling")]
            bench_stats: None,
        };

        #[cfg(feature = "alloc-profiling")]
        if demo_active {
            app.alloc_hud.set_visible(false);
            bench::scenario::apply(&mut app, 0);
        }

        app
    }

    fn disconnect_media(&mut self) {
        self.media.disconnect_audio();
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.media.disconnect_camera();
            self.state.camera.detach();
        }
        #[cfg(target_os = "linux")]
        {
            self.media.disconnect_screen();
            // Drop attached screen views and any in-progress picker together.
            self.state.screen = ScreenUiState::new();
        }
    }

    fn logout(&mut self) {
        self.disconnect_media();
        self.state.pending_nav = None;
        self.state.data.logout();
        self.state.auth_screen = AppScreen::Login;
    }

    pub fn tick_logic(&mut self, ctx: &egui::Context) {
        self.state
            .data
            .tick_message_runtime(ctx.cumulative_frame_nr());
        #[cfg(feature = "alloc-profiling")]
        self.alloc_hud.begin_frame(ctx.input(|i| i.time));

        // HUD тикает каждый логический кадр — если он виден, гоним repaint, иначе egui
        // не перерисует без движения курсора и HUD замрёт.
        #[cfg(feature = "alloc-profiling")]
        if self.alloc_hud.visible() {
            ctx.request_repaint();
        }

        #[cfg(feature = "alloc-profiling")]
        {
            // finished_desc сообщает, завершился ли текущий режим и какой он был (Copy — заимствование bench уже снято).
            let finished_desc: Option<bench::BenchMode> = if let Some(bench) = &mut self.bench_stats
            {
                let dt = ctx.input(|i| i.stable_dt).max(0.0).min(0.1) as f64;
                // Реальный скролл ползунка каждой из N лент (bench_scroll_offsets), не глобальный delta.
                let chat_ids: Vec<u64> = self
                    .state
                    .data
                    .chats()
                    .chats
                    .iter()
                    .take(4)
                    .map(|c| c.id)
                    .collect();
                bench.apply_feeds_scroll(&mut self.state.chats, &chat_ids, dt);
                let allocs = self.alloc_hud.last_frame_allocs();
                let bytes = self.alloc_hud.last_frame_bytes();
                if bench.record_frame(self.alloc_hud.last_frame_ms(), allocs, bytes) {
                    if let Some(report) = bench.finish() {
                        tracing::info!(target: "voxy::bench_stats", mode=%report.mode, scenario=report.scenario, avg=report.avg, p50=report.p50, p95=report.p95, p99=report.p99, max=report.max, avg_allocs=report.avg_allocs_per_frame, avg_bytes=report.avg_bytes_per_frame, frames=report.frames, "bench stats finished");
                    }
                    Some(bench.mode)
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(finished_mode) = finished_desc {
                // Предыдущее заимствование bench завершено — self свободен для переназначения.
                let next_mode: Option<bench::BenchMode> = match finished_mode {
                    bench::BenchMode::Static => {
                        // Аванс сценария: если сценарии кончились → динамика 1 панели.
                        let idx = self
                            .bench_stats
                            .as_ref()
                            .map(|b| b.scenario_idx)
                            .unwrap_or(0);
                        if idx + 1 < bench::scenario::BENCH_SCENARIO_COUNT {
                            let mut b = bench::BenchStats::default();
                            b.set_scenario(idx + 1);
                            b.start(bench::BenchMode::Static, self);
                            self.bench_stats = Some(b);
                            None
                        } else {
                            Some(bench::BenchMode::Dynamic { panes: 1 })
                        }
                    }
                    bench::BenchMode::Dynamic { panes: 1 } => {
                        Some(bench::BenchMode::Dynamic { panes: 2 })
                    }
                    bench::BenchMode::Dynamic { panes: 2 } => {
                        Some(bench::BenchMode::Dynamic { panes: 3 })
                    }
                    bench::BenchMode::Dynamic { panes: 3 } => {
                        Some(bench::BenchMode::Dynamic { panes: 4 })
                    }
                    bench::BenchMode::Dynamic { .. } => None,
                };
                if let Some(mode) = next_mode {
                    let mut b = bench::BenchStats::default();
                    b.start(mode, self);
                    self.bench_stats = Some(b);
                } else {
                    self.bench_stats = None; // весь прогон завершён
                }
            }
        }

        #[cfg(feature = "alloc-profiling")]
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
        #[cfg(feature = "alloc-profiling")]
        if let Some(idx) = bench_idx_to_apply {
            bench::scenario::apply(self, idx);
        }

        lib_utils::alloc_scope!("app::logic");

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

        // Тик плеера (автопрогресс при playing)
        let dt = ctx.input(|i| i.stable_dt).max(0.0).min(0.1) as f64;
        self.state.player.tick(dt);

        #[cfg(not(target_arch = "wasm32"))]
        if self.media.camera_is_connected() || self.state.camera.is_active() {
            self.state.camera.tick(ctx);
        }
        #[cfg(target_os = "linux")]
        if self.media.screen_is_connected() || self.state.screen.is_active() {
            self.state.screen.tick(ctx, &mut self.media);
        }

        #[cfg(not(target_arch = "wasm32"))]
        if let Some(stream) = self.media.take_camera_stream() {
            self.state.camera.attach(ctx, stream);
        }

        let now_s = ctx.input(|i| i.time);
        let earliest_typing_deadline = self.state.data.sweep_typing_deadlines(now_s);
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
        let top_bar_rem = self.state.top_bar_visible_until - now_s;

        if has_loading || has_voice_play || has_video_play || has_call {
            ctx.request_repaint();
        } else {
            let mut next_wake: Option<f64> = None;
            if self.state.chats.has_visible_typing {
                // Анимации точек «печатает...» достаточно 4 FPS вместо полного рендера на 60+ FPS.
                next_wake = Some(0.25);
            }
            if let Some(deadline) = earliest_typing_deadline {
                let rem = (deadline - now_s).max(0.0);
                next_wake = Some(next_wake.map_or(rem, |w| w.min(rem)));
            }
            if top_bar_rem > 0.0 {
                next_wake = Some(next_wake.map_or(top_bar_rem, |w| w.min(top_bar_rem)));
            }
            if let Some(delay_secs) = next_wake {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(delay_secs));
            }
        }
    }

    pub fn draw_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (screen_w, now_secs) = ui.input(|i| {
            let w = i.raw.screen_rect.map(|r| r.width()).unwrap_or(1280.0);
            let t = i.time;
            (w, t)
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
                                let _ = self
                                    .dock
                                    .root()
                                    .tab(ComponentRef::new(registry::COMP_CHATS, 0));
                            }
                            ScreenNavAction::OpenScreen(next_auth) => {
                                self.state.auth_screen = next_auth;
                            }
                            _ => {}
                        }
                    }
                });

            #[cfg(feature = "alloc-profiling")]
            self.alloc_hud.end_frame_and_draw(&ctx, now_secs);

            #[cfg(feature = "alloc-profiling")]
            if let Some(bench) = &mut self.bench_alloc {
                bench.end_frame();
                self.draw_bench_overlay(ui);
            }
            return;
        }

        if self.state.data.close_voice_tab_requested() {
            self.state.data.set_close_voice_tab_requested(false);
            self.state.data.end_call();
            self.disconnect_media();
            remove_all_voice_tabs(&mut self.dock);
        }

        let mut requested_theme: Option<ThemePreset> = None;
        let has_modal =
            self.state.prefs.open || self.state.cmd_palette.open || self.state.show_floating_window;

        self.process_pending_nav(screen_w, now_secs);

        {
            let _ = now_secs;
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
                                self.logout();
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
                                CallBannerAction::Disconnect => self.disconnect_media(),
                            }
                        }
                    }
                });
            });
        }

        if !self.state.data.is_logged_in() {
            ctx.request_repaint();
            return;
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

                self.state.chats.has_visible_typing = false;

                lib_utils::alloc_scope!("dock::show_dock");
                let mut env_state = registry::AppEnvState {
                    app: &mut self.state,
                    media: &mut self.media,
                };
                // Безопасная привязка времени жизни реестра поведения (&self без состояния) на время кадра
                let reg_ref: &ComponentRegistry<registry::AppEnvState<'_>> =
                    unsafe { std::mem::transmute(&self.registry) };
                let mut env = Env {
                    world: &mut self.dock,
                    registry: reg_ref,
                    state: &mut env_state,
                    out: &mut self.pending_dock_events,
                    depth: 0,
                };
                show_dock(ui, &mut env);
                let now = ui.input(|i| i.time);
                let log = self.dock.take_shadow_log();
                if !log.is_empty() && now - self.shadow_last_log >= 1.0 {
                    self.shadow_last_log = now;
                    for m in log {
                        tracing::warn!(
                            component = ?m.component,
                            saved = m.saved_shapes,
                            fresh = m.fresh_shapes,
                            first_diff = ?m.first_diff,
                            saved_kind = m.saved_kind,
                            fresh_kind = m.fresh_kind,
                            "panel cache shadow mismatch: ревизия не учла изменение вида"
                        );
                    }
                }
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

        if let Some(preset) = requested_theme {
            self.set_theme(&ctx, preset);
        }

        #[cfg(feature = "alloc-profiling")]
        self.alloc_hud.end_frame_and_draw(&ctx, now_secs);

        #[cfg(feature = "alloc-profiling")]
        if ui
            .ctx()
            .input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::B))
        {
            let mut b = bench::BenchStats::default();
            b.start(bench::BenchMode::Static, self);
            self.bench_stats = Some(b);
        }

        #[cfg(feature = "alloc-profiling")]
        if let Some(bench) = &mut self.bench_alloc {
            bench.end_frame();
        }
    }

    #[cfg(feature = "alloc-profiling")]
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
                        ui.label(format!("{}/{}", bench.frames_on_scenario, 225));
                        ui.end_row();

                        if let Some(report) = bench.bench_report() {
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
                                        text.push_str(&format!(
                                            "
  {} — {} ({}B)",
                                            s.name, s.count, s.bytes
                                        ));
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
                let _ = self
                    .dock
                    .root()
                    .tab(ComponentRef::new(registry::COMP_CHATS, 0));
            }
            AppScreen::Voice => self.open_voice_split(),
            other => {
                let target = registry::ref_from_screen(&other);
                let _ = self.dock.root().tab(target);
            }
        }
    }

    fn open_voice_split(&mut self) {
        self.state.show_guideline_overlay = false;
        let voice_ref = ComponentRef::new(registry::COMP_VOICE, 0);
        let root_id = self.dock.root_space();
        let _ = self.dock.apply(DockOp::Split {
            of: Target::Root(root_id),
            scope: Scope::Panel,
            edge: Edge::Right,
            comp: voice_ref,
            ratio: 0.4,
            name: None,
        });
    }

    pub(crate) fn open_chat_thread(&mut self, chat_id: u64, _available_w: f32) {
        self.state.show_guideline_overlay = false;
        self.state.data.select_chat(chat_id);
        self.state.chats.selected_chat_id = Some(chat_id);

        let target = ComponentRef::new(registry::COMP_THREAD, chat_id);
        if self.dock.find(target).is_some() {
            let _ = self.dock.apply(DockOp::Focus {
                what: Target::Ref(target),
            });
            self.state.data.set_green_outline_chat_id(Some(chat_id));
            return;
        }

        let root_id = self.dock.root_space();
        let _ = self.dock.apply(DockOp::Split {
            of: Target::Root(root_id),
            scope: Scope::Panel,
            edge: Edge::Right,
            comp: target,
            ratio: 0.5,
            name: None,
        });
        self.state.data.set_green_outline_chat_id(Some(chat_id));
    }

    pub fn open_media_player(&mut self, chat_id: Option<u64>, _available_w: f32) {
        let player_ref = ComponentRef::new(registry::COMP_PLAYER, chat_id.unwrap_or(0));
        if self.dock.find(player_ref).is_some() {
            let _ = self.dock.apply(DockOp::Focus {
                what: Target::Ref(player_ref),
            });
            return;
        }
        let chats_ref = ComponentRef::new(registry::COMP_CHATS, 0);
        if self.dock.find(chats_ref).is_some() {
            let _ = self.dock.apply(DockOp::Embed {
                host: Target::Ref(chats_ref),
                slot: registry::SLOT_DOCK,
                comp: player_ref,
                name: None,
            });
        } else {
            let _ = self.dock.root().tab(player_ref);
        }
    }

    fn process_pending_nav(&mut self, available_w: f32, now_secs: f64) {
        lib_utils::alloc_scope!("app::process_nav");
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
                let _ = self
                    .dock
                    .root()
                    .tab(ComponentRef::new(registry::COMP_GROUP_PROFILE, chat_id));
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
                self.open_voice_split();
            }
            ScreenNavAction::OpenPreferences => {
                self.state.data.clear_popup_context();
                self.state.prefs.open = true;
            }
            ScreenNavAction::CloseScreen(screen) => {
                if screen == AppScreen::Voice {
                    self.state.data.end_call();
                    self.disconnect_media();
                    remove_all_voice_tabs(&mut self.dock);
                } else {
                    let target = registry::ref_from_screen(&screen);
                    let _ = self.dock.apply(DockOp::Close {
                        what: Target::Ref(target),
                    });
                }
            }
        }
    }
}

impl eframe::App for VoxyApp {
    #[cfg(not(target_arch = "wasm32"))]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(sender) = self.message_shutdown.take() {
            self.state.data.shutdown_message_runtime(sender);
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick_logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw_ui(ui);
    }
}
