use eframe::CreationContext;
use egui::{Align, CornerRadius, Frame, Key, Layout, Margin, RichText, Stroke, Vec2};
use egui_dock::{DockArea, DockState, Style, TabViewer};

use crate::media::MediaController;
use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{
    CallBannerAction, TelemetryHealth, TransferState, VoxyButton, VoxyPillSlider, VoxyTextInput,
    voxy_call_banner, voxy_empty_state, voxy_file_transfer_card, voxy_kbd, voxy_switch,
    voxy_telemetry_card, voxy_tree_item, voxy_unread_badge,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::voxy_ui::screens::camera::CameraUiState;
use crate::voxy_ui::screens::chat_screen::{ChatsScreenState, show_chats_screen};
#[cfg(target_os = "linux")]
use crate::voxy_ui::screens::screen::ScreenUiState;
use crate::voxy_ui::screens::ui_kit::{GuidelinePage, UiKitState};
use crate::voxy_ui::screens::voice::VoiceUiState;
use crate::voxy_ui::{ThemePreset, VoxyTheme};

#[derive(Clone, PartialEq, Eq, Debug, Hash)]
enum Tab {
    Chats,
    Voice,
    #[cfg(not(target_arch = "wasm32"))]
    Camera,
    #[cfg(target_os = "linux")]
    Screen,
    Explorer,
    Editor(String),
    Inspector,
    UiKit,
}

#[derive(Clone, Debug)]
struct Card {
    id: u64,
    title: String,
    body: String,
    owner: Tab,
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
    cards: Vec<Card>,
    next_id: u64,
    dragging: Option<u64>,
    show_floating_window: bool,
    show_guideline_overlay: bool,
    active_theme: ThemePreset,
    editor_counter: usize,
    explorer_search: String,
    selected_card_id: Option<u64>,
    mic_muted: bool,
    prefs: PreferencesState,
    cmd_palette: CommandPaletteState,
    chats: ChatsScreenState,
    ui_kit: UiKitState,
    voice: VoiceUiState,
    #[cfg(not(target_arch = "wasm32"))]
    camera: CameraUiState,
    #[cfg(target_os = "linux")]
    screen: ScreenUiState,
}

impl AppState {
    pub fn new() -> Self {
        let mut state = Self {
            cards: Vec::new(),
            next_id: 1,
            dragging: None,
            show_floating_window: false,
            show_guideline_overlay: false,
            active_theme: ThemePreset::Espresso,
            editor_counter: 0,
            explorer_search: String::new(),
            selected_card_id: Some(1),
            mic_muted: false,
            prefs: PreferencesState::default(),
            cmd_palette: CommandPaletteState::default(),
            chats: ChatsScreenState::default(),
            ui_kit: UiKitState::default(),
            voice: VoiceUiState::default(),
            #[cfg(not(target_arch = "wasm32"))]
            camera: CameraUiState::new(),
            #[cfg(target_os = "linux")]
            screen: ScreenUiState::new(),
        };
        for i in 0..4 {
            state.spawn_card(Tab::Explorer, format!("Item #{i}"));
        }
        state
    }

    fn spawn_card(&mut self, owner: Tab, title: String) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.cards.push(Card {
            id,
            title,
            body: format!("Содержимое карточки #{id}."),
            owner,
        });
        id
    }

    fn cards_of(&self, tab: &Tab) -> Vec<Card> {
        self.cards
            .iter()
            .filter(|c| &c.owner == tab)
            .cloned()
            .collect()
    }

    fn move_card(&mut self, card_id: u64, target: Tab) {
        if let Some(card) = self.cards.iter_mut().find(|c| c.id == card_id) {
            card.owner = target;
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
        match tab {
            Tab::Chats => "Чаты".into(),
            Tab::Voice => "Voice".into(),
            #[cfg(not(target_arch = "wasm32"))]
            Tab::Camera => "Camera".into(),
            #[cfg(target_os = "linux")]
            Tab::Screen => "Screen".into(),
            Tab::Explorer => "Explorer".into(),
            Tab::Editor(name) => name.clone().into(),
            Tab::Inspector => "Inspector".into(),
            Tab::UiKit => "Гайдлайн".into(),
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        match tab {
            Tab::Chats => {
                show_chats_screen(ui, &mut self.state.chats);
                if self.state.chats.open_settings_requested {
                    self.state.chats.open_settings_requested = false;
                    self.state.prefs.open = true;
                }
            }
            Tab::Voice => self.state.voice.ui(ui, self.media),
            #[cfg(not(target_arch = "wasm32"))]
            Tab::Camera => self.state.camera.ui(ui, self.media),
            #[cfg(target_os = "linux")]
            Tab::Screen => self.state.screen.ui(ui, self.media),
            Tab::Explorer => self.ui_explorer(ui),
            Tab::Editor(name) => self.ui_editor(ui, name),
            Tab::Inspector => self.ui_inspector(ui),
            Tab::UiKit => self.state.ui_kit.ui(ui),
        }
    }

    fn is_closeable(&self, tab: &Self::Tab) -> bool {
        matches!(tab, Tab::Editor(_))
    }
}

impl<'a> VoxyTabViewer<'a> {
    fn ui_explorer(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Файлы / элементы");
            voxy_unread_badge(ui, self.state.cards.len() as u32, false);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(VoxyButton::new("+ Добавить").primary().small())
                    .clicked()
                {
                    let n = self.state.cards.len();
                    self.state.spawn_card(Tab::Explorer, format!("Item #{n}"));
                }
            });
        });
        ui.separator();

        VoxyTextInput::new(&mut self.state.explorer_search)
            .search()
            .placeholder("Фильтр элементов...")
            .show(ui);
        ui.add_space(6.0);

        let query = self.state.explorer_search.to_lowercase();
        let cards: Vec<Card> = self
            .state
            .cards_of(&Tab::Explorer)
            .into_iter()
            .filter(|c| query.is_empty() || c.title.to_lowercase().contains(&query))
            .collect();

        if cards.is_empty() {
            if voxy_empty_state(
                ui,
                VoxyIcon::Folder,
                "Ничего не найдено",
                "Создайте новый элемент или сбросьте фильтр",
                Some("+ Создать элемент"),
            ) {
                let n = self.state.cards.len();
                self.state.spawn_card(Tab::Explorer, format!("Item #{n}"));
                self.state.explorer_search.clear();
            }
            return;
        }

        for card in cards {
            let selected = self.state.selected_card_id == Some(card.id);
            if voxy_tree_item(ui, 0, None, VoxyIcon::File, &card.title, selected, None).clicked() {
                self.state.selected_card_id = Some(card.id);
            }
            draw_draggable_card(ui, self.state, &card, Tab::Explorer);
        }
    }

    fn ui_editor(&mut self, ui: &mut egui::Ui, name: &str) {
        ui.heading(format!("Редактор: {name}"));
        ui.separator();
        ui.label("Перетащи сюда карточку:");

        let tab = Tab::Editor(name.to_string());
        let cards = self.state.cards_of(&tab);
        if cards.is_empty() {
            let _ = voxy_empty_state(
                ui,
                VoxyIcon::File,
                "Вкладка пуста",
                "Перетащите карточку за :: из Explorer или Inspector",
                None,
            );
        }
        for card in cards {
            draw_draggable_card(ui, self.state, &card, tab.clone());
        }
    }

    fn ui_inspector(&mut self, ui: &mut egui::Ui) {
        ui.heading("Инспектор & Телеметрия");
        ui.separator();

        ui.horizontal(|ui| {
            voxy_telemetry_card(
                ui,
                "RTT",
                "18 ms",
                TelemetryHealth::Good,
                &[22.0, 19.0, 18.0, 20.0, 18.0],
            );
            voxy_telemetry_card(
                ui,
                "Jitter",
                "1.9 ms",
                TelemetryHealth::Good,
                &[2.1, 2.0, 1.8, 2.0, 1.9],
            );
        });

        ui.add_space(8.0);
        let _ = voxy_file_transfer_card(
            ui,
            "design-tokens.tokens.json",
            "20.5 KB • Готово",
            1.0,
            TransferState::Completed,
        );

        ui.add_space(8.0);
        let cards = self.state.cards_of(&Tab::Inspector);
        ui.label(format!(
            "Всего карточек: {} (в инспекторе: {})",
            self.state.cards.len(),
            cards.len()
        ));
        ui.add_space(6.0);
        for card in cards {
            draw_draggable_card(ui, self.state, &card, Tab::Inspector);
        }
    }
}

fn draw_draggable_card(ui: &mut egui::Ui, state: &mut AppState, card: &Card, owner: Tab) {
    let theme = VoxyTheme::current(ui);
    let frame = egui::Frame::group(ui.style())
        .fill(ui.visuals().extreme_bg_color)
        .inner_margin(egui::Margin::same(8));

    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let handle = ui
                .label(egui::RichText::new("::").monospace().size(14.0).weak())
                .interact(egui::Sense::drag());
            if handle.drag_started() {
                state.dragging = Some(card.id);
            }
            ui.label(egui::RichText::new(&card.title).strong());

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (c_r, c_resp) =
                    ui.allocate_exact_size(egui::Vec2::splat(18.0), egui::Sense::click());
                paint_icon(
                    ui.painter(),
                    c_r.shrink(3.0),
                    VoxyIcon::Close,
                    if c_resp.hovered() {
                        theme.danger
                    } else {
                        theme.text_muted
                    },
                );
                if c_resp.clicked() {
                    state.cards.retain(|c| c.id != card.id);
                }
            });
        });
        ui.label(egui::RichText::new(&card.body).small().weak());
    });

    if let Some(dragged_id) = state.dragging {
        if dragged_id != card.id {
            let rect = ui.allocate_space(egui::vec2(ui.available_width(), 4.0)).1;
            if ui.rect_contains_pointer(rect) && ui.input(|i| i.pointer.any_released()) {
                state.move_card(dragged_id, owner);
                state.dragging = None;
            }
        }
    }
}

pub struct VoxyApp {
    state: AppState,
    dock: DockState<Tab>,
    media: MediaController,
}

impl VoxyApp {
    pub fn new(cc: &CreationContext, address: String) -> Self {
        let mut state = AppState::new();
        state.voice.address = address.clone();

        let mut dock = DockState::new(vec![
            Tab::Chats,
            Tab::Voice,
            #[cfg(not(target_arch = "wasm32"))]
            Tab::Camera,
            #[cfg(target_os = "linux")]
            Tab::Screen,
            Tab::UiKit,
        ]);
        let surface = dock.main_surface_mut();

        let _ = surface.split_right(
            egui_dock::NodeIndex::root(),
            0.76,
            vec![Tab::Explorer, Tab::Inspector],
        );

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

    fn focus_or_open_tab(&mut self, target: Tab) {
        if let Some(pos) = self.dock.find_tab(&target) {
            self.dock.set_active_tab(pos);
        } else {
            self.dock.main_surface_mut().push_to_focused_leaf(target);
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
        if toggle_palette {
            self.state.cmd_palette.open = !self.state.cmd_palette.open;
            self.state.cmd_palette.query.clear();
        }
        if toggle_prefs {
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

        if ctx.input(|i| i.pointer.any_released()) {
            if let Some(card_id) = self.state.dragging.take() {
                if let Some((_rect, tab)) = self.dock.find_active_focused() {
                    let target = tab.clone();
                    self.state.move_card(card_id, target);
                }
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let mut requested_theme: Option<ThemePreset> = None;
        let has_modal =
            self.state.prefs.open || self.state.cmd_palette.open || self.state.show_floating_window;

        if has_modal && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.state.prefs.open = false;
            self.state.cmd_palette.open = false;
            self.state.show_floating_window = false;
        }

        let prev_active_tab = self.dock.find_active_focused().map(|(_, t)| t.clone());

        egui::Panel::top("top_menu").show(ui, |ui| {
            ui.add_enabled_ui(!has_modal, |ui| {
                egui::MenuBar::new().ui(ui, |ui| {
                    ui.menu_button("Файл", |ui| {
                        if ui.add(VoxyButton::new("Новый редактор")).clicked() {
                            let name = format!("file_{}.rs", self.state.editor_counter);
                            self.state.editor_counter += 1;
                            let surface = self.dock.main_surface_mut();
                            surface.push_to_focused_leaf(Tab::Editor(name));
                        }
                        if ui.add(VoxyButton::new("Настройки (Ctrl+,)")).clicked() {
                            self.state.prefs.open = true;
                            ui.close_kind(egui::UiKind::Menu);
                        }
                        if ui.add(VoxyButton::new("Выход").danger()).clicked() {
                            ui.send_viewport_cmd(egui::ViewportCommand::Close);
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

                    if ui.add(VoxyButton::new("Настройки").small()).clicked() {
                        self.state.prefs.open = !self.state.prefs.open;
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

                    ui.separator();
                    ui.checkbox(&mut self.state.show_floating_window, "Плавающее окно");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        voxy_kbd(ui, "Ctrl+K");
                    });
                });

                let flag = {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        self.media.audio_is_connected() || self.media.camera_is_connected()
                    }

                    #[cfg(target_arch = "wasm32")]
                    self.media.audio_is_connected()
                };

                if flag {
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
                        self.state.mic_muted,
                        camera_on,
                        screen_on,
                    ) {
                        match act {
                            CallBannerAction::ToggleMic => {
                                self.state.mic_muted = !self.state.mic_muted;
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

        egui::Panel::bottom("hint").show(ui, |ui| {
            ui.add_enabled_ui(!has_modal, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Ctrl+K — Палитра команд • Ctrl+, — Настройки • Гайдлайн — 4 страницы UI Kit.");
                });
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_enabled_ui(!has_modal, |ui| {
                if self.state.show_guideline_overlay {
                    self.state.ui_kit.ui(ui);
                    return;
                }

                let mut viewer = VoxyTabViewer {
                    state: &mut self.state,
                    media: &mut self.media,
                };
                DockArea::new(&mut self.dock)
                    .style(Style::from_egui(ui.style()))
                    .show_inside(ui, &mut viewer);
            });
        });

        // Если пользователь переключил вкладку или открыл гайдлайн — закрываем модальные окна
        let cur_active_tab = self.dock.find_active_focused().map(|(_, t)| t.clone());
        if cur_active_tab != prev_active_tab || self.state.show_guideline_overlay {
            self.state.prefs.open = false;
            self.state.cmd_palette.open = false;
        }

        // Полупрозрачный затемняющий «блюр»-оверлей поверх заблокированного интерфейса
        if has_modal {
            let screen_rect = ui.ctx().viewport_rect();
            egui::Area::new(egui::Id::new("modal_backdrop_blur"))
                .order(egui::Order::Middle)
                .fixed_pos(screen_rect.min)
                .show(ui.ctx(), |ui| {
                    let (rect, resp) =
                        ui.allocate_exact_size(screen_rect.size(), egui::Sense::click());
                    let p = ui.painter();
                    // Многослойная вуаль для эффекта матового затемнения (frosted glass dim)
                    p.rect_filled(
                        rect,
                        CornerRadius::ZERO,
                        egui::Color32::from_rgba_unmultiplied(10, 9, 8, 175),
                    );
                    p.rect_filled(
                        rect,
                        CornerRadius::ZERO,
                        egui::Color32::from_rgba_unmultiplied(28, 25, 22, 65),
                    );
                    if resp.clicked() {
                        self.state.prefs.open = false;
                        self.state.cmd_palette.open = false;
                        self.state.show_floating_window = false;
                    }
                });
        }

        if self.state.show_floating_window {
            let mut open = self.state.show_floating_window;
            egui::Window::new("Плавающее окно")
                .order(egui::Order::Foreground)
                .open(&mut open)
                .resizable(true)
                .show(ui, |ui| {
                    ui.label("Отдельное окно.");
                });
            self.state.show_floating_window = open;
        }

        if let Some(theme_from_modal) = self.show_preferences_modal(ui.ctx()) {
            requested_theme = Some(theme_from_modal);
        }

        if let Some(theme_from_palette) = self.show_command_palette_modal(ui.ctx()) {
            requested_theme = Some(theme_from_palette);
        }

        if let Some(preset) = requested_theme {
            self.set_theme(ui.ctx(), preset);
        }
    }
}

impl VoxyApp {
    fn show_preferences_modal(&mut self, ctx: &egui::Context) -> Option<ThemePreset> {
        if !self.state.prefs.open {
            return None;
        }

        let mut open = self.state.prefs.open;
        let mut chosen_theme = None;
        let active_theme_id = self.state.active_theme;

        egui::Window::new("Настройки Voxy")
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_size([720.0, 440.0])
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let cur_theme = VoxyTheme::current(ui);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(185.0, 360.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(185.0);
                            ui.label(
                                RichText::new("УЧЁТНАЯ ЗАПИСЬ")
                                    .size(10.0)
                                    .strong()
                                    .color(cur_theme.text_muted),
                            );
                            ui.add_space(4.0);
                            if voxy_tree_item(
                                ui,
                                0,
                                None,
                                VoxyIcon::Settings,
                                "Профиль и ключи",
                                self.state.prefs.section == 0,
                                None,
                            )
                            .clicked()
                            {
                                self.state.prefs.section = 0;
                            }

                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("ПРИЛОЖЕНИЕ")
                                    .size(10.0)
                                    .strong()
                                    .color(cur_theme.text_muted),
                            );
                            ui.add_space(4.0);

                            let nav = [
                                (1, VoxyIcon::Mic, "Голос и аудио"),
                                (2, VoxyIcon::Palette, "Внешний вид и тема"),
                                (3, VoxyIcon::Server, "Графика и рендер"),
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
                        Vec2::new(content_w, 360.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(content_w);
                            match self.state.prefs.section {
                                0 => {
                                    ui.label(
                                        RichText::new("Профиль и интерфейс")
                                            .strong()
                                            .size(15.0)
                                            .color(cur_theme.text_highlight),
                                    );
                                    ui.label(
                                        RichText::new("Локальные настройки клиента Voxy")
                                            .size(11.5)
                                            .color(cur_theme.text_muted),
                                    );
                                    ui.add_space(12.0);
                                    ui.label(format!("Endpoint: {}", self.state.voice.address));
                                }
                                1 => {
                                    ui.label(
                                        RichText::new("Голос и аудио")
                                            .strong()
                                            .size(15.0)
                                            .color(cur_theme.text_highlight),
                                    );
                                    ui.label(
                                        RichText::new(
                                            "Настройка микрофона, буфера и шумоподавления",
                                        )
                                        .size(11.5)
                                        .color(cur_theme.text_muted),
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
                                        ui.label("Аппаратное шумоподавление");
                                    });
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        voxy_switch(ui, &mut self.state.prefs.stereo_hifi);
                                        ui.label("Стерео режим высокой чёткости (Opus Music)");
                                    });
                                }
                                2 => {
                                    ui.label(
                                        RichText::new("Оформление и цветовая палитра")
                                            .strong()
                                            .size(15.0)
                                            .color(cur_theme.text_highlight),
                                    );
                                    ui.label(
                                        RichText::new("Выбор темы из дизайн-системы Voxy")
                                            .size(11.5)
                                            .color(cur_theme.text_muted),
                                    );
                                    ui.add_space(12.0);
                                    for preset in ThemePreset::ALL {
                                        let is_cur = active_theme_id == preset;
                                        let btn = if is_cur {
                                            VoxyButton::new(preset.label()).primary()
                                        } else {
                                            VoxyButton::new(preset.label())
                                        };
                                        if ui.add(btn).clicked() {
                                            chosen_theme = Some(preset);
                                        }
                                        ui.add_space(6.0);
                                    }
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
                                        ui.label("Аппаратное ускорение рендера (Glow)");
                                    });
                                }
                            }
                        },
                    );
                });
            });

        self.state.prefs.open = open;
        chosen_theme
    }

    fn show_command_palette_modal(&mut self, ctx: &egui::Context) -> Option<ThemePreset> {
        if !self.state.cmd_palette.open {
            return None;
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.state.cmd_palette.open = false;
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
                    .placeholder("Введите команду (чаты, голос, гайдлайн, тема, настройки)...")
                    .show(ui);
                ui.add_space(8.0);

                let commands = [
                    (0, "Перейти в Чаты", "Tab"),
                    (1, "Перейти в Голосовой канал (Voice)", "Tab"),
                    (2, "Открыть Гайдлайн компонентов (4 страницы)", "UI Kit"),
                    (3, "Переключить микрофон (Mute / Unmute)", "Alt+M"),
                    (4, "Открыть Настройки Voxy", "Ctrl+,"),
                    (5, "Тема: Espresso (Warm Dark)", "Theme"),
                    (6, "Тема: True Dark (Slate)", "Theme"),
                    (7, "Тема: Warm Light (Linen)", "Theme"),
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

        self.state.cmd_palette.open = open;

        if let Some(act) = triggered_action {
            self.state.cmd_palette.open = false;
            match act {
                0 => self.focus_or_open_tab(Tab::Chats),
                1 => self.focus_or_open_tab(Tab::Voice),
                2 => self.state.show_guideline_overlay = true,
                3 => self.state.mic_muted = !self.state.mic_muted,
                4 => self.state.prefs.open = true,
                5 => chosen_theme = Some(ThemePreset::Espresso),
                6 => chosen_theme = Some(ThemePreset::TrueDark),
                7 => chosen_theme = Some(ThemePreset::WarmLinen),
                _ => {}
            }
        }

        chosen_theme
    }
}
