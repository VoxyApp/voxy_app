use eframe::CreationContext;
use egui::{Align, CornerRadius, Frame, Key, Layout, Margin, RichText, Sense, Stroke, Vec2};
use egui_dock::{DockArea, DockState, Style, TabViewer};

use crate::media::MediaController;
use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{
    CallBannerAction, PresenceStatus, VoxyButton, VoxyPillSlider, VoxyTextInput, voxy_call_banner,
    voxy_empty_state, voxy_kbd, voxy_presence_avatar, voxy_status_tag, voxy_switch, voxy_tree_item,
    voxy_unread_badge,
};
use crate::voxy_ui::data_manager::{AppScreen, DataManager, ScreenNavAction, SearchContext};
use crate::voxy_ui::screens::app_screens::{
    show_group_profile_screen, show_loading_screen, show_login_screen, show_notifications_screen,
    show_profile_screen, show_register_screen, show_two_factor_screen,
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
use crate::voxy_ui::{ThemePreset, VoxyTheme};

#[derive(Clone, PartialEq, Eq, Debug, Hash)]
enum Tab {
    Chats,
    ChatThread(u64),
    Notifications,
    Profile,
    GroupProfile(u64),
    Voice,
    #[cfg(not(target_arch = "wasm32"))]
    Camera,
    #[cfg(target_os = "linux")]
    Screen,
    UiKit,
}

impl Tab {
    fn from_screen(screen: AppScreen) -> Self {
        match screen {
            AppScreen::Chats
            | AppScreen::Login
            | AppScreen::TwoFactor
            | AppScreen::Register
            | AppScreen::Loading
            | AppScreen::Servers
            | AppScreen::Search => Tab::Chats,
            AppScreen::ChatThread(id) => Tab::ChatThread(id),
            AppScreen::Notifications => Tab::Notifications,
            AppScreen::Profile => Tab::Profile,
            AppScreen::GroupProfile(id) => Tab::GroupProfile(id),
            AppScreen::Voice => Tab::Voice,
            #[cfg(not(target_arch = "wasm32"))]
            AppScreen::Camera => Tab::Camera,
            #[cfg(target_os = "linux")]
            AppScreen::Screen => Tab::Screen,
            AppScreen::UiKit => Tab::UiKit,
        }
    }

    fn label(&self, dm: &DataManager) -> String {
        match self {
            Tab::Chats => "Чаты".into(),
            Tab::ChatThread(id) => dm
                .chats
                .iter()
                .find(|c| c.id == *id)
                .map(|c| format!("Чат: {}", c.title))
                .unwrap_or_else(|| format!("Чат #{id}")),
            Tab::Notifications => "Уведомления".into(),
            Tab::Profile => "Профиль".into(),
            Tab::GroupProfile(id) => dm
                .chats
                .iter()
                .find(|c| c.id == *id)
                .map(|c| format!("Группа: {}", c.title))
                .unwrap_or_else(|| "Профиль чата".into()),
            Tab::Voice => {
                if dm.call.active {
                    format!("Звонок: {}", dm.call.peer_name)
                } else {
                    "Голос / Звонок".into()
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Tab::Camera => "Камера".into(),
            #[cfg(target_os = "linux")]
            Tab::Screen => "Экран".into(),
            Tab::UiKit => "Гайдлайн".into(),
        }
    }
}

struct PreferencesState {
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

struct CommandPaletteState {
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

struct AppState {
    data: DataManager,
    auth_screen: AppScreen,
    search_drawer_open: bool,
    show_floating_window: bool,
    show_guideline_overlay: bool,
    active_theme: ThemePreset,
    prefs: PreferencesState,
    cmd_palette: CommandPaletteState,
    chats: ChatsScreenState,
    voice: VoiceUiState,
    #[cfg(not(target_arch = "wasm32"))]
    camera: CameraUiState,
    #[cfg(target_os = "linux")]
    screen: ScreenUiState,
    ui_kit: UiKitState,
    pending_nav: Option<ScreenNavAction>,
    top_bar_visible_until: f64,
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
        }
    }
}

struct VoxyTabViewer<'a> {
    state: &'a mut AppState,
    media: &'a mut MediaController,
}

impl<'a> TabViewer for VoxyTabViewer<'a> {
    type Tab = Tab;

    fn id(&mut self, tab: &mut Self::Tab) -> egui::Id {
        egui::Id::new(tab)
    }

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        tab.label(&self.state.data).into()
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        let state = &mut *self.state;
        match tab {
            Tab::Chats => {
                show_chats_screen(ui, &mut state.chats, &mut state.data);
                Self::collect_chat_events(state);
            }
            Tab::ChatThread(chat_id) => {
                show_single_chat_thread_screen(ui, &mut state.chats, &mut state.data, *chat_id);
                Self::collect_chat_events(state);
            }
            Tab::Notifications => {
                if let Some(act) = show_notifications_screen(ui, &mut state.data) {
                    state.pending_nav = Some(act);
                }
            }
            Tab::Profile => {
                if let Some(act) = show_profile_screen(ui, &mut state.data) {
                    state.pending_nav = Some(act);
                }
            }
            Tab::GroupProfile(chat_id) => {
                if let Some(act) = show_group_profile_screen(ui, &mut state.data, *chat_id) {
                    state.pending_nav = Some(act);
                }
            }
            Tab::Voice => {
                state.voice.ui(
                    ui,
                    self.media,
                    &mut state.data,
                    #[cfg(not(target_arch = "wasm32"))]
                    &mut state.camera,
                );
                if let Some(act) = state.voice.pending_nav.take() {
                    state.pending_nav = Some(act);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Tab::Camera => state.camera.ui(ui, self.media),
            #[cfg(target_os = "linux")]
            Tab::Screen => state.screen.ui(ui, self.media),
            Tab::UiKit => state.ui_kit.ui(ui),
        }
    }

    fn is_closeable(&self, tab: &Self::Tab) -> bool {
        !matches!(tab, Tab::Chats)
    }
}

impl<'a> VoxyTabViewer<'a> {
    fn collect_chat_events(state: &mut AppState) {
        if state.chats.open_settings_requested {
            state.chats.open_settings_requested = false;
            state.prefs.open = true;
        }
        if let Some(ctx) = state.chats.requested_search_context.take() {
            state.data.search_context = ctx;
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
            state.data.call.overlay_over_chat = false;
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

pub struct VoxyApp {
    state: AppState,
    dock: DockState<Tab>,
    media: MediaController,
}

fn remove_all_voice_tabs(dock: &mut DockState<Tab>) {
    while let Some(path) = dock.find_tab(&Tab::Voice) {
        let _ = dock.remove_tab(path);
    }
}

impl VoxyApp {
    pub fn new(cc: &CreationContext, address: String) -> Self {
        let mut state = AppState::new();
        state.voice.address = address.clone();

        let dock = DockState::new(vec![Tab::Chats]);

        ThemePreset::Espresso.build().install(&cc.egui_ctx);

        Self {
            state,
            dock,
            media: MediaController::spawn(address),
        }
    }

    fn set_theme(&mut self, ctx: &egui::Context, preset: ThemePreset) {
        self.state.active_theme = preset;
        preset.build().install(ctx);
    }

    fn open_singleton_screen(&mut self, screen: AppScreen) {
        self.state.show_guideline_overlay = false;
        match screen {
            AppScreen::Login | AppScreen::TwoFactor | AppScreen::Register | AppScreen::Loading => {
                self.state.data.auth.logged_in = false;
                self.state.auth_screen = screen;
            }
            AppScreen::Search => {
                self.state.search_drawer_open = true;
            }
            AppScreen::Servers => {
                self.state.chats.active_nav = crate::voxy_ui::BottomNavTab::Servers;
                self.open_singleton_tab(Tab::Chats);
            }
            other => {
                let target = Tab::from_screen(other);
                self.open_singleton_tab(target);
            }
        }
    }

    fn open_singleton_tab(&mut self, target: Tab) {
        if let Some(pos) = self.dock.find_tab(&target) {
            self.dock.set_active_tab(pos);
        } else {
            self.dock.main_surface_mut().push_to_focused_leaf(target);
        }
    }

    fn open_chat_thread(&mut self, chat_id: u64, available_w: f32) {
        self.state.show_guideline_overlay = false;
        self.state.data.selected_chat_id = Some(chat_id);
        self.state.chats.selected_chat_id = Some(chat_id);

        let target = Tab::ChatThread(chat_id);
        if let Some(pos) = self.dock.find_tab(&target) {
            self.dock.set_active_tab(pos);
            self.state.data.green_outline_chat_id = Some(chat_id);
            return;
        }

        if available_w >= 860.0 {
            let surface = self.dock.main_surface_mut();
            let _ = surface.split_right(egui_dock::NodeIndex::root(), 0.62, vec![target]);
            self.state.data.green_outline_chat_id = Some(chat_id);
        } else {
            self.state.chats.main_chats_selected_id = Some(chat_id);
            self.dock.main_surface_mut().push_to_focused_leaf(target);
        }
    }

    fn process_pending_nav(&mut self, available_w: f32, now_secs: f64) {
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
                self.open_singleton_tab(Tab::GroupProfile(chat_id));
            }
            ScreenNavAction::StartCall { chat_id, title } => {
                self.state.data.start_call(chat_id, title, now_secs);
                self.media.request_audio_connect();
                self.open_singleton_screen(AppScreen::Voice);
            }
            ScreenNavAction::StartServerCall { channel_id, title } => {
                let already_in_channel = self.state.data.joined_voice_channel_id
                    == Some(channel_id)
                    && self.state.data.call.active;
                if !already_in_channel {
                    self.state
                        .data
                        .start_server_call(channel_id, title, now_secs);
                    self.state.data.joined_voice_channel_id = Some(channel_id);
                    self.media.request_audio_connect();
                } else {
                    self.state.show_guideline_overlay = false;
                    if let Some(pos) = self.dock.find_tab(&Tab::Voice) {
                        self.dock.set_active_tab(pos);
                    } else {
                        let surface = self.dock.main_surface_mut();
                        let _ = surface.split_right(
                            egui_dock::NodeIndex::root(),
                            0.65,
                            vec![Tab::Voice],
                        );
                    }
                }
            }
            ScreenNavAction::OpenPreferences => {
                self.state.data.popup_context_rect = None;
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
                    while let Some(pos) = self.dock.find_tab(&Tab::Voice) {
                        let _ = self.dock.remove_tab(pos);
                    }
                } else {
                    let target = Tab::from_screen(screen);
                    while let Some(pos) = self.dock.find_tab(&target) {
                        let _ = self.dock.remove_tab(pos);
                    }
                }
            }
        }
    }
}

impl eframe::App for VoxyApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (toggle_palette, toggle_prefs) = ctx.input(|i| {
            let cmd = i.modifiers.command || i.modifiers.ctrl;
            (
                cmd && i.key_pressed(Key::K),
                cmd && i.key_pressed(Key::Comma),
            )
        });
        if toggle_palette && self.state.data.auth.logged_in {
            self.state.cmd_palette.open = !self.state.cmd_palette.open;
            self.state.cmd_palette.query.clear();
        }
        if toggle_prefs && self.state.data.auth.logged_in {
            self.state.prefs.open = !self.state.prefs.open;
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

        let has_typing = self.state.data.chats.iter().any(|c| c.is_typing);
        let has_loading =
            !self.state.data.auth.logged_in && self.state.auth_screen == AppScreen::Loading;
        let has_voice_play = self.state.chats.playing_voice_msg_id.is_some();
        let has_video_play = self
            .state
            .data
            .file_preview
            .as_ref()
            .map(|p| {
                matches!(
                    p.kind,
                    crate::voxy_ui::data_manager::PreviewMediaKind::Video
                ) && p.video_playing
            })
            .unwrap_or(false);
        let has_call = self.state.data.call.active;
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

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let (screen_w, now_secs, hover_top_y) = ui.input(|i| {
            let w = i.raw.screen_rect.map(|r| r.width()).unwrap_or(1280.0);
            let t = i.time;
            let hy = i.pointer.hover_pos().map(|p| p.y).unwrap_or(9999.0);
            (w, t, hy)
        });

        if !self.state.data.auth.logged_in {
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
                                self.state.data.auth.logged_in = true;
                                self.open_singleton_tab(Tab::Chats);
                            }
                            ScreenNavAction::OpenScreen(next_auth) => {
                                self.state.auth_screen = next_auth;
                            }
                            _ => {}
                        }
                    }
                });
            return;
        }

        if self.state.data.call.close_voice_tab_requested {
            self.state.data.call.close_voice_tab_requested = false;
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

                            let unread = self.state.data.unread_notifications_count() as u32;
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

                    if self.media.audio_is_connected() && !self.state.data.call.active {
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
                            self.state.data.call.mic_muted,
                            camera_on,
                            screen_on,
                        ) {
                            match act {
                                CallBannerAction::ToggleMic => {
                                    self.state.data.call.mic_muted =
                                        !self.state.data.call.mic_muted;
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

        // Основной экран (чаты, каналы, звонки) всегда остаётся открытым под попапами без внешней прокрутки окна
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

                let mut style = Style::from_egui(ui.style());
                style.tab_bar.height = 24.0;

                let mut viewer = VoxyTabViewer {
                    state: &mut self.state,
                    media: &mut self.media,
                };
                DockArea::new(&mut self.dock)
                    .style(style)
                    .show_inside(ui, &mut viewer);
            });

        // Тёмный слой поверх всего приложения/окна, блокирующий клики по фону (Order::Middle < Order::Foreground)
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

        // Попап-окна поверх всего содержимого (Order::Foreground)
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
    }
}

impl VoxyApp {
    fn show_preferences_popup(&mut self, ctx: &egui::Context) -> Option<ThemePreset> {
        if !self.state.prefs.open {
            return None;
        }

        let mut open = self.state.prefs.open;
        let mut chosen_theme = None;
        let active_theme_id = self.state.active_theme;

        egui::Window::new("Настройки")
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_size([720.0, 450.0])
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let cur_theme = VoxyTheme::current(ui);

                Frame::new()
                    .fill(cur_theme.bg_card)
                    .stroke(Stroke::new(1.0, cur_theme.border_subtle))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            voxy_presence_avatar(
                                ui,
                                &self.state.data.profile.initials,
                                42.0,
                                PresenceStatus::Online,
                            );
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(&self.state.data.profile.full_name)
                                        .strong()
                                        .size(15.0)
                                        .color(cur_theme.text_highlight),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{} • {}",
                                        self.state.data.profile.username,
                                        self.state.data.profile.role
                                    ))
                                    .size(11.5)
                                    .color(cur_theme.accent_light),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.add(VoxyButton::new("Выйти").danger().small()).clicked()
                                {
                                    self.state.data.logout();
                                    self.state.auth_screen = AppScreen::Login;
                                    self.state.prefs.open = false;
                                }
                            });
                        });
                    });

                ui.add_space(10.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(185.0, 310.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(185.0);
                            let nav = [
                                (1, VoxyIcon::Mic, "Голос и аудио"),
                                (2, VoxyIcon::Palette, "Внешний вид и тема"),
                                (3, VoxyIcon::Server, "Графика и рендер"),
                                (0, VoxyIcon::Settings, "Уведомления"),
                            ];
                            for (idx, icon, label) in nav {
                                if voxy_tree_item(
                                    ui,
                                    0,
                                    None,
                                    icon,
                                    label,
                                    self.state.prefs.section == idx,
                                    None,
                                )
                                .clicked()
                                {
                                    self.state.prefs.section = idx;
                                }
                            }
                        },
                    );

                    ui.separator();

                    let content_w = 490.0;
                    ui.allocate_ui_with_layout(
                        Vec2::new(content_w, 310.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(content_w);
                            match self.state.prefs.section {
                                0 => {
                                    ui.label(
                                        RichText::new("Уведомления")
                                            .strong()
                                            .size(15.0)
                                            .color(cur_theme.text_highlight),
                                    );
                                    ui.add_space(10.0);
                                    ui.horizontal(|ui| {
                                        voxy_switch(
                                            ui,
                                            &mut self.state.data.profile.notifications_enabled,
                                        );
                                        ui.label("Звуки и оповещения об упоминаниях @user");
                                    });
                                }
                                1 => {
                                    ui.label(
                                        RichText::new("Голос и аудио")
                                            .strong()
                                            .size(15.0)
                                            .color(cur_theme.text_highlight),
                                    );
                                    ui.add_space(10.0);
                                    let devs = [
                                        "Системный микрофон по умолчанию",
                                        "USB Audio Interface (Stereo 48kHz)",
                                    ];
                                    egui::ComboBox::from_id_salt("modal_pref_mic")
                                        .width(content_w)
                                        .selected_text(devs[self.state.prefs.input_device])
                                        .show_ui(ui, |ui| {
                                            for (i, d) in devs.iter().enumerate() {
                                                ui.selectable_value(
                                                    &mut self.state.prefs.input_device,
                                                    i,
                                                    *d,
                                                );
                                            }
                                        });
                                    ui.add_space(10.0);
                                    ui.add(VoxyPillSlider::new(
                                        &mut self.state.prefs.input_volume,
                                        0.0..=100.0,
                                        "Усиление микрофона",
                                    ));
                                    ui.add_space(10.0);
                                    ui.horizontal(|ui| {
                                        voxy_switch(ui, &mut self.state.prefs.noise_suppression);
                                        ui.label("Шумоподавление");
                                    });
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        voxy_switch(ui, &mut self.state.prefs.stereo_hifi);
                                        ui.label("Стерео режим (Opus)");
                                    });
                                }
                                2 => {
                                    ui.label(
                                        RichText::new("Внешний вид и тема")
                                            .strong()
                                            .size(15.0)
                                            .color(cur_theme.text_highlight),
                                    );
                                    ui.add_space(12.0);
                                    let mut selected_preset = active_theme_id;
                                    egui::ComboBox::from_id_salt("prefs_theme_dropdown")
                                        .width(content_w)
                                        .selected_text(selected_preset.label())
                                        .show_ui(ui, |ui| {
                                            for preset in ThemePreset::ALL {
                                                if ui
                                                    .selectable_value(
                                                        &mut selected_preset,
                                                        preset,
                                                        preset.label(),
                                                    )
                                                    .clicked()
                                                {
                                                    chosen_theme = Some(preset);
                                                }
                                            }
                                        });
                                }
                                _ => {
                                    ui.label(
                                        RichText::new("Графика и рендер")
                                            .strong()
                                            .size(15.0)
                                            .color(cur_theme.text_highlight),
                                    );
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        voxy_switch(ui, &mut self.state.prefs.hw_accel);
                                        ui.label("Аппаратное ускорение рендера");
                                    });
                                }
                            }
                        },
                    );
                });
            });

        self.state.prefs.open = self.state.prefs.open && open;
        chosen_theme
    }

    fn show_command_palette_popup(&mut self, ctx: &egui::Context) -> Option<ThemePreset> {
        if !self.state.cmd_palette.open {
            return None;
        }

        let mut open = self.state.cmd_palette.open;
        let mut triggered_action: Option<usize> = None;
        let mut chosen_theme = None;

        egui::Window::new("Command Palette")
            .order(egui::Order::Foreground)
            .title_bar(false)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .fixed_size([460.0, 310.0])
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 90.0))
            .show(ctx, |ui| {
                let theme = VoxyTheme::current(ui);
                VoxyTextInput::new(&mut self.state.cmd_palette.query)
                    .search()
                    .placeholder(
                        "Введите команду (чаты, сервера, поиск, уведомления, настройки)...",
                    )
                    .show(ui);
                ui.add_space(8.0);

                let commands = [
                    (0, "Открыть Чаты", "Screen"),
                    (1, "Открыть Сервера", "Screen"),
                    (2, "Открыть Поиск", "Search"),
                    (3, "Открыть Уведомления", "Screen"),
                    (4, "Открыть Звонок / Голос", "Screen"),
                    (5, "Открыть Настройки", "Ctrl+,"),
                    (6, "Тема: Espresso (Warm Dark)", "Theme"),
                    (7, "Тема: True Dark (Slate)", "Theme"),
                    (8, "Тема: Warm Light (Linen)", "Theme"),
                ];

                let q = self.state.cmd_palette.query.to_lowercase();
                for (id, title, hint) in commands {
                    if !q.is_empty() && !title.to_lowercase().contains(&q) {
                        continue;
                    }
                    let resp = Frame::new()
                        .fill(theme.bg_card)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(title).size(13.0).color(theme.text_primary));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    voxy_kbd(ui, hint);
                                });
                            });
                        })
                        .response
                        .interact(egui::Sense::click());

                    if resp.clicked() {
                        triggered_action = Some(id);
                    }
                    ui.add_space(4.0);
                }
            });

        self.state.cmd_palette.open = self.state.cmd_palette.open && open;

        if let Some(act) = triggered_action {
            self.state.cmd_palette.open = false;
            match act {
                0 => self.open_singleton_screen(AppScreen::Chats),
                1 => self.open_singleton_screen(AppScreen::Servers),
                2 => {
                    self.state.data.search_context = SearchContext::GlobalEverywhere;
                    self.state.search_drawer_open = true;
                }
                3 => self.open_singleton_screen(AppScreen::Notifications),
                4 => self.open_singleton_screen(AppScreen::Voice),
                5 => self.state.prefs.open = true,
                6 => chosen_theme = Some(ThemePreset::Espresso),
                7 => chosen_theme = Some(ThemePreset::TrueDark),
                8 => chosen_theme = Some(ThemePreset::WarmLinen),
                _ => {}
            }
        }

        chosen_theme
    }

    fn show_search_popup(&mut self, ctx: &egui::Context) -> Option<ScreenNavAction> {
        if !self.state.search_drawer_open {
            return None;
        }

        let mut open = self.state.search_drawer_open;
        let mut closed_by_backdrop = false;
        let mut nav = None;
        let ctx_title = self.state.data.search_context.title(&self.state.data);

        let screen_rect = ctx.content_rect();

        let is_local_search = !matches!(
            self.state.data.search_context,
            SearchContext::GlobalEverywhere
        );
        let win_w = if is_local_search {
            self.state
                .data
                .popup_context_rect
                .map(|[x0, _, x1, _]| (x1 - x0 - 32.0).clamp(280.0, 480.0))
                .unwrap_or(440.0)
                .min((screen_rect.width() - 24.0).max(240.0))
        } else {
            500.0_f32.min((screen_rect.width() - 24.0).max(260.0))
        };
        let win_h = if is_local_search {
            self.state
                .data
                .popup_context_rect
                .map(|[_, y0, _, y1]| (y1 - y0 - 32.0).clamp(240.0, 360.0))
                .unwrap_or(340.0)
                .min((screen_rect.height() - 24.0).max(200.0))
        } else {
            380.0_f32.min((screen_rect.height() - 24.0).max(220.0))
        };

        let (pos_x, pos_y) = if is_local_search {
            if let Some([x0, y0, x1, y1]) = self.state.data.popup_context_rect {
                let l_rect =
                    egui::Rect::from_min_max(egui::Pos2::new(x0, y0), egui::Pos2::new(x1, y1));
                let mut backdrop_clicked = false;
                egui::Area::new(egui::Id::new("voxy_local_search_backdrop"))
                    .order(egui::Order::Middle)
                    .fixed_pos(l_rect.min)
                    .show(ctx, |ui| {
                        let (lr, lresp) = ui.allocate_exact_size(l_rect.size(), Sense::click());
                        ui.painter().rect_filled(
                            lr,
                            CornerRadius::same(12),
                            egui::Color32::from_rgba_unmultiplied(8, 7, 6, 175),
                        );
                        if lresp.clicked() {
                            backdrop_clicked = true;
                        }
                    });
                if backdrop_clicked {
                    closed_by_backdrop = true;
                }
                let cx = (l_rect.center().x - win_w * 0.5).clamp(
                    screen_rect.left() + 12.0,
                    (screen_rect.right() - win_w - 12.0).max(screen_rect.left() + 12.0),
                );
                let cy = (l_rect.top() + 24.0).clamp(
                    screen_rect.top() + 12.0,
                    (screen_rect.bottom() - win_h - 12.0).max(screen_rect.top() + 12.0),
                );
                (cx, cy)
            } else {
                let cx = (screen_rect.center().x - win_w * 0.5).max(screen_rect.left() + 12.0);
                let cy = (screen_rect.top() + 56.0).max(screen_rect.top() + 12.0);
                (cx, cy)
            }
        } else {
            let cx = (screen_rect.center().x - win_w * 0.5).max(screen_rect.left() + 12.0);
            let cy = (screen_rect.top() + 56.0).max(screen_rect.top() + 12.0);
            (cx, cy)
        };

        egui::Window::new("Поиск")
            .id(egui::Id::new("voxy_search_popup_stable"))
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .fixed_size([win_w, win_h])
            .fixed_pos(egui::Pos2::new(pos_x, pos_y))
            .show(ctx, |ui| {
                let theme = VoxyTheme::current(ui);
                voxy_status_tag(ui, &ctx_title, theme.accent);
                ui.add_space(8.0);

                let placeholder = match self.state.data.search_context {
                    SearchContext::ChatList => "Поиск по названиям и сообщениям чатов...",
                    SearchContext::SingleChat(_) => "Поиск сообщений внутри этого чата...",
                    SearchContext::Servers => "Поиск сообщений, каналов и серверов...",
                    SearchContext::GlobalEverywhere => {
                        "Поиск по пользователям (@user или имя) и чатам..."
                    }
                };
                VoxyTextInput::new(&mut self.state.data.search_query)
                    .id_salt("voxy_search_popup_input")
                    .search()
                    .placeholder(placeholder)
                    .width((win_w - 28.0).max(160.0))
                    .show(ui);
                ui.separator();

                let q = self.state.data.search_query.trim().to_lowercase();
                let list_h = (ui.available_height() - 8.0).max(100.0);
                egui::ScrollArea::vertical()
                    .id_salt("voxy_search_results_scroll")
                    .max_height(list_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.state.data.search_context {
                        SearchContext::Servers => {
                            let mut results = Vec::new();
                            for srv in &self.state.data.servers {
                                for ch in &srv.channels {
                                    if let Some(msgs) = srv.messages_by_channel.get(&ch.id) {
                                        for m in msgs {
                                            if q.is_empty()
                                                || m.text.to_lowercase().contains(&q)
                                                || m.author.to_lowercase().contains(&q)
                                                || ch.name.to_lowercase().contains(&q)
                                                || srv.name.to_lowercase().contains(&q)
                                            {
                                                results.push((
                                                    srv.id,
                                                    srv.name.clone(),
                                                    ch.id,
                                                    ch.name.clone(),
                                                    m.author.clone(),
                                                    m.text.clone(),
                                                    m.timestamp.clone(),
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                            if results.is_empty() {
                                let _ = voxy_empty_state(
                                    ui,
                                    VoxyIcon::Search,
                                    "Сообщения на серверах не найдены",
                                    "Попробуйте другой запрос",
                                    None,
                                );
                            } else {
                                for (sid, sname, cid, cname, author, mtext, ts) in results {
                                    let resp = Frame::new()
                                        .fill(theme.bg_card)
                                        .stroke(Stroke::new(1.0, theme.border_subtle))
                                        .corner_radius(theme.radius)
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                voxy_status_tag(ui, &sname, theme.accent);
                                                ui.label(
                                                    RichText::new(format!("# {cname}"))
                                                        .strong()
                                                        .size(12.5)
                                                        .color(theme.accent_light),
                                                );
                                                ui.label(
                                                    RichText::new(format!("• {author}"))
                                                        .size(11.5)
                                                        .color(theme.text_muted),
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(&ts)
                                                                .size(10.5)
                                                                .color(theme.text_muted),
                                                        );
                                                    },
                                                );
                                            });
                                            ui.add_space(3.0);
                                            ui.label(
                                                RichText::new(&mtext)
                                                    .size(12.5)
                                                    .color(theme.text_primary),
                                            );
                                        })
                                        .response
                                        .interact(Sense::click());
                                    if resp.clicked() {
                                        self.state.data.selected_server_id = Some(sid);
                                        self.state.data.selected_server_channel_id = Some(cid);
                                        self.state.data.server_list_collapsed = true;
                                        self.state.search_drawer_open = false;
                                        nav = Some(ScreenNavAction::OpenScreen(AppScreen::Servers));
                                    }
                                    ui.add_space(4.0);
                                }
                            }
                        }
                        SearchContext::SingleChat(target_cid) => {
                            let msgs = self
                                .state
                                .data
                                .messages_by_chat
                                .get(&target_cid)
                                .cloned()
                                .unwrap_or_default();
                            for m in msgs.into_iter().filter(|m| {
                                q.is_empty()
                                    || m.text.to_lowercase().contains(&q)
                                    || m.author.to_lowercase().contains(&q)
                            }) {
                                let resp = Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(
                                            RichText::new(&m.author)
                                                .strong()
                                                .size(12.5)
                                                .color(theme.accent_light),
                                        );
                                        ui.label(RichText::new(&m.text).size(12.5));
                                    })
                                    .response
                                    .interact(Sense::click());
                                if resp.clicked() {
                                    self.state.search_drawer_open = false;
                                    nav = Some(ScreenNavAction::OpenChat(target_cid));
                                }
                                ui.add_space(4.0);
                            }
                        }
                        SearchContext::ChatList | SearchContext::GlobalEverywhere => {
                            for chat in &self.state.data.chats {
                                if !q.is_empty()
                                    && !chat.title.to_lowercase().contains(&q)
                                    && !chat.preview_text.to_lowercase().contains(&q)
                                {
                                    continue;
                                }
                                let resp = Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(
                                            RichText::new(&chat.title)
                                                .strong()
                                                .size(13.0)
                                                .color(theme.text_highlight),
                                        );
                                        ui.label(
                                            RichText::new(&chat.preview_text)
                                                .size(12.0)
                                                .color(theme.text_muted),
                                        );
                                    })
                                    .response
                                    .interact(Sense::click());
                                if resp.clicked() {
                                    self.state.search_drawer_open = false;
                                    nav = Some(ScreenNavAction::OpenChat(chat.id));
                                }
                                ui.add_space(4.0);
                            }
                        }
                    });
            });

        if closed_by_backdrop {
            open = false;
        }
        self.state.search_drawer_open = self.state.search_drawer_open && open;
        nav
    }

    fn show_media_overlay_window(&mut self, ctx: &egui::Context) {
        let Some(mut preview) = self.state.data.file_preview.clone() else {
            return;
        };
        let is_text = matches!(
            preview.kind,
            crate::voxy_ui::data_manager::PreviewMediaKind::Text
        );
        let is_video = matches!(
            preview.kind,
            crate::voxy_ui::data_manager::PreviewMediaKind::Video
        );

        let screen_rect = ctx.content_rect();
        let target_rect = preview
            .context_rect
            .map(|[x0, y0, x1, y1]| {
                egui::Rect::from_min_max(
                    egui::Pos2::new(x0.min(x1), y0.min(y1)),
                    egui::Pos2::new(x0.max(x1), y0.max(y1)),
                )
            })
            .filter(|r| r.width() > 80.0 && r.height() > 80.0)
            .map(|r| r.intersect(screen_rect))
            .filter(|r| r.width() > 80.0 && r.height() > 80.0)
            .unwrap_or(screen_rect);

        // Dark backdrop covers the ENTIRE local parent component
        egui::Area::new(egui::Id::new("voxy_media_local_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(target_rect.min)
            .show(ctx, |ui| {
                let (br, bresp) = ui.allocate_exact_size(target_rect.size(), Sense::click());
                ui.painter().rect_filled(
                    br,
                    CornerRadius::same(12),
                    egui::Color32::from_rgba_unmultiplied(6, 5, 4, 210),
                );
                if bresp.clicked() {
                    self.state.data.file_preview = None;
                }
            });

        if self.state.data.file_preview.is_none() {
            return;
        }

        let mut open = true;
        let title = if is_text {
            preview.file_name.as_str()
        } else if is_video {
            "Видео"
        } else {
            "Фото"
        };

        // Compact popup window centered inside target_rect (does NOT stretch to fill full parent)
        let parent_w = target_rect.width().max(220.0);
        let parent_h = target_rect.height().max(180.0);
        let desired_w = if is_text { 480.0_f32 } else { 480.0_f32 };
        let desired_h = if is_text {
            280.0_f32
        } else if is_video {
            300.0_f32
        } else {
            270.0_f32
        };
        let pop_w = desired_w.min((parent_w - 32.0).max(180.0));
        let pop_h = desired_h.min((parent_h - 32.0).max(160.0));

        let px = (target_rect.center().x - pop_w * 0.5).clamp(
            target_rect.left() + 16.0,
            (target_rect.right() - pop_w - 16.0).max(target_rect.left() + 16.0),
        );
        let py = (target_rect.center().y - pop_h * 0.5).clamp(
            target_rect.top() + 16.0,
            (target_rect.bottom() - pop_h - 16.0).max(target_rect.top() + 16.0),
        );

        egui::Window::new(title)
            .id(egui::Id::new((
                "voxy_media_popup_bounded",
                is_text,
                is_video,
            )))
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .fixed_size([pop_w, pop_h])
            .fixed_pos(egui::Pos2::new(px, py))
            .show(ctx, |ui| {
                let theme = VoxyTheme::current(ui);
                if preview.video_playing && is_video {
                    let dt = ui.input(|i| i.unstable_dt).clamp(0.005, 0.05);
                    preview.video_progress = (preview.video_progress + dt * 0.06) % 1.0;
                }

                let inner_w = (pop_w - 28.0).max(140.0);
                if is_text {
                    let fixed_box_h = (pop_h - 62.0).max(100.0);
                    egui::Frame::new()
                        .fill(theme.bg_canvas)
                        .stroke(Stroke::new(1.0, theme.border_subtle))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new((inner_w - 20.0).max(100.0), fixed_box_h),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    egui::ScrollArea::vertical()
                                        .id_salt("popup_text_preview_scroll_bounded")
                                        .max_height(fixed_box_h)
                                        .auto_shrink([false, true])
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(&preview.text_body)
                                                    .monospace()
                                                    .size(12.5)
                                                    .color(theme.text_primary),
                                            );
                                        });
                                },
                            );
                        });
                } else {
                    let controls_reserve = if is_video { 38.0 } else { 8.0 };
                    let media_h = (pop_h - 52.0 - controls_reserve).max(90.0);
                    let (r, r_resp) =
                        ui.allocate_exact_size(Vec2::new(inner_w, media_h), Sense::hover());
                    ui.painter()
                        .rect_filled(r, CornerRadius::same(10), theme.bg_card);
                    ui.painter().rect_stroke(
                        r,
                        CornerRadius::same(10),
                        Stroke::new(1.0, theme.border_subtle),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        &preview.text_body,
                        egui::FontId::proportional(13.0),
                        theme.text_primary,
                    );

                    if r_resp.hovered() {
                        let band_h = 30.0_f32.min(media_h * 0.45);
                        let band_rect = egui::Rect::from_min_max(
                            egui::Pos2::new(r.left(), r.bottom() - band_h),
                            r.right_bottom(),
                        );
                        ui.painter().rect_filled(
                            band_rect,
                            CornerRadius {
                                nw: 0,
                                ne: 0,
                                sw: 10,
                                se: 10,
                            },
                            egui::Color32::from_rgba_unmultiplied(10, 9, 8, 185),
                        );
                        ui.painter().text(
                            egui::Pos2::new(band_rect.left() + 12.0, band_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            &preview.file_name,
                            egui::FontId::proportional(12.0),
                            theme.text_highlight,
                        );
                    }
                }

                if is_video {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let lbl = if preview.video_playing {
                            "Пауза"
                        } else {
                            "Играть"
                        };
                        if ui.add(VoxyButton::new(lbl).primary().small()).clicked() {
                            preview.video_playing = !preview.video_playing;
                        }

                        let bar_w = (inner_w - 76.0).max(50.0);
                        let (bar_r, bar_resp) =
                            ui.allocate_exact_size(Vec2::new(bar_w, 14.0), Sense::click_and_drag());
                        if bar_resp.clicked() || bar_resp.dragged() {
                            if let Some(pos) = bar_resp.interact_pointer_pos() {
                                preview.video_progress =
                                    ((pos.x - bar_r.left()) / bar_r.width()).clamp(0.0, 1.0);
                            }
                        }

                        let track_r = egui::Rect::from_center_size(
                            bar_r.center(),
                            Vec2::new(bar_r.width(), 6.0),
                        );
                        ui.painter()
                            .rect_filled(track_r, CornerRadius::same(3), theme.bg_element);
                        let fill_r = egui::Rect::from_min_size(
                            track_r.min,
                            Vec2::new(track_r.width() * preview.video_progress, track_r.height()),
                        );
                        ui.painter()
                            .rect_filled(fill_r, CornerRadius::same(3), theme.accent);
                        let knob_x = (track_r.left() + track_r.width() * preview.video_progress)
                            .clamp(track_r.left() + 5.0, track_r.right() - 5.0);
                        ui.painter().circle_filled(
                            egui::Pos2::new(knob_x, track_r.center().y),
                            5.5,
                            theme.text_highlight,
                        );
                    });
                }
            });

        if !open {
            self.state.data.file_preview = None;
        } else {
            self.state.data.file_preview = Some(preview);
        }
    }
    fn show_floating_popup(&mut self, ctx: &egui::Context) {
        if !self.state.show_floating_window {
            return;
        }
        let mut open = self.state.show_floating_window;
        egui::Window::new("Плавающее окно")
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label("Окно поверх текущего экрана.");
            });
        self.state.show_floating_window = self.state.show_floating_window && open;
    }
}
