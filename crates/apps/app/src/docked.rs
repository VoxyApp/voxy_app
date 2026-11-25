use eframe::CreationContext;
use egui_dock::{DockArea, DockState, Style, TabViewer};

use crate::camera_ui::CameraUiState;
use crate::media::MediaController;
#[cfg(not(windows))]
use crate::screen_ui::ScreenUiState;
use crate::voice_ui::VoiceUiState;
use crate::voxy_ui::{VoxyTheme, VoxyUiExt};

#[derive(Clone, PartialEq, Eq, Debug, Hash)]
enum Tab {
    Explorer,
    Editor(String),
    Inspector,
    Voice,
    Camera,
    #[cfg(not(windows))]
    Screen,
}

#[derive(Clone, Debug)]
struct Card {
    id: u64,
    title: String,
    body: String,
    owner: Tab,
}

struct AppState {
    cards: Vec<Card>,
    next_id: u64,
    dragging: Option<u64>,
    show_floating_window: bool,
    editor_counter: usize,
    voice: VoiceUiState,
    camera: CameraUiState,
    #[cfg(not(windows))]
    screen: ScreenUiState,
}

impl AppState {
    pub fn new() -> Self {
        let mut state = Self {
            cards: Vec::new(),
            next_id: 1,
            dragging: None,
            show_floating_window: false,
            editor_counter: 0,
            voice: VoiceUiState::default(),
            camera: CameraUiState::new(),
            #[cfg(not(windows))]
            screen: ScreenUiState::new(),
        };
        for i in 0..5 {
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
    theme: &'a VoxyTheme,
}

impl<'a> TabViewer for VoxyTabViewer<'a> {
    type Tab = Tab;

    fn id(&mut self, tab: &mut Self::Tab) -> egui::Id {
        egui::Id::new(tab)
    }

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        match tab {
            Tab::Explorer => "📁 Explorer".into(),
            Tab::Editor(name) => format!("📝 {name}").into(),
            Tab::Inspector => "🔍 Inspector".into(),
            Tab::Voice => "🎙 Voice".into(),
            Tab::Camera => "🎥 Camera".into(),
            #[cfg(not(windows))]
            Tab::Screen => "🖥 Screen".into(),
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        match tab {
            Tab::Explorer => self.ui_explorer(ui),
            Tab::Editor(name) => self.ui_editor(ui, name),
            Tab::Inspector => self.ui_inspector(ui),
            Tab::Voice => self.state.voice.ui(ui, self.media, self.theme),
            Tab::Camera => self.state.camera.ui(ui, self.media, self.theme),
            #[cfg(not(windows))]
            Tab::Screen => self.state.screen.ui(ui, self.media, self.theme),
        }
    }

    fn is_closeable(&self, tab: &Self::Tab) -> bool {
        matches!(tab, Tab::Editor(_))
    }
}

impl<'a> VoxyTabViewer<'a> {
    fn ui_explorer(&mut self, ui: &mut egui::Ui) {
        ui.heading("Файлы / элементы");
        ui.separator();

        if ui
            .add_voxy_button("➕ Добавить элемент", self.theme)
            .clicked()
        {
            let n = self.state.cards.len();
            self.state.spawn_card(Tab::Explorer, format!("Item #{n}"));
        }
        ui.add_space(6.0);

        let cards = self.state.cards_of(&Tab::Explorer);
        for card in cards {
            draw_draggable_card(ui, self.state, &card, Tab::Explorer, self.theme);
        }
    }

    fn ui_editor(&mut self, ui: &mut egui::Ui, name: &str) {
        ui.heading(format!("Редактор: {name}"));
        ui.separator();
        ui.label("Перетащи сюда карточку:");

        let tab = Tab::Editor(name.to_string());
        let cards = self.state.cards_of(&tab);
        if cards.is_empty() {
            ui.weak("(пусто)");
        }
        for card in cards {
            draw_draggable_card(ui, self.state, &card, tab.clone(), self.theme);
        }
    }

    fn ui_inspector(&mut self, ui: &mut egui::Ui) {
        ui.heading("Инспектор");
        ui.separator();

        let cards = self.state.cards_of(&Tab::Inspector);
        ui.label(format!("Всего карточек: {}", self.state.cards.len()));
        ui.label(format!("В инспекторе: {}", cards.len()));
        ui.add_space(6.0);
        for card in cards {
            draw_draggable_card(ui, self.state, &card, Tab::Inspector, self.theme);
        }
    }
}

fn draw_draggable_card(
    ui: &mut egui::Ui,
    state: &mut AppState,
    card: &Card,
    owner: Tab,
    theme: &VoxyTheme,
) {
    let frame = egui::Frame::group(ui.style())
        .fill(ui.visuals().extreme_bg_color)
        .inner_margin(egui::Margin::same(8));

    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let handle = ui.label(egui::RichText::new("⠿").size(16.0).weak());
            if handle.drag_started() {
                state.dragging = Some(card.id);
            }
            ui.label(egui::RichText::new(&card.title).strong());

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_voxy_small("✖", theme).clicked() {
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
    theme: VoxyTheme,
}

impl VoxyApp {
    pub fn new(cc: &CreationContext, address: String) -> Self {
        let mut state = AppState::new();
        state.voice.address = address.clone();

        // Layout: 2 панели.
        //   ┌───────────────────────────┬──────────────┐
        //   │  Voice | Camera | Screen  │  Explorer    │
        //   │                           │  Inspector   │  ← табы
        //   └───────────────────────────┴──────────────┘
        //         0.75                         0.25
        let mut dock = DockState::new(vec![
            Tab::Voice,
            Tab::Camera,
            #[cfg(not(windows))]
            Tab::Screen,
        ]);
        let surface = dock.main_surface_mut();

        let _ = surface.split_right(
            egui_dock::NodeIndex::root(),
            0.75,
            vec![Tab::Explorer, Tab::Inspector],
        );

        let theme = VoxyTheme::brown();
        theme.apply(&cc.egui_ctx);

        Self {
            state,
            dock,
            media: MediaController::spawn(address),
            theme,
        }
    }
}

impl eframe::App for VoxyApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.media.poll();

        self.state.camera.tick(ctx);
        #[cfg(not(windows))]
        self.state.screen.tick(ctx, &mut self.media);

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
        egui::Panel::top("top_menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("Файл", |ui| {
                    if ui.add_voxy_button("Новый редактор", &self.theme).clicked() {
                        let name = format!("file_{}.rs", self.state.editor_counter);
                        self.state.editor_counter += 1;
                        let surface = self.dock.main_surface_mut();
                        surface.push_to_focused_leaf(Tab::Editor(name));
                    }
                    if ui.add_voxy_button("Выход", &self.theme).clicked() {
                        ui.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });

                ui.menu_button("Тема", |ui| {
                    if ui.add_voxy_button("Тёмная", &self.theme).clicked() {
                        self.theme = VoxyTheme::dark();
                        self.theme.apply(ui.ctx());
                        ui.close_kind(egui::UiKind::Menu);
                    }
                    if ui.add_voxy_button("Светлая", &self.theme).clicked() {
                        self.theme = VoxyTheme::light();
                        self.theme.apply(ui.ctx());
                        ui.close_kind(egui::UiKind::Menu);
                    }
                    if ui.add_voxy_button("Коричневая", &self.theme).clicked() {
                        self.theme = VoxyTheme::brown();
                        self.theme.apply(ui.ctx());
                        ui.close_kind(egui::UiKind::Menu);
                    }
                });

                ui.separator();
                ui.label(format!("Карточек: {}", self.state.cards.len()));
                ui.checkbox(&mut self.state.show_floating_window, "Плавающее окно");
            });
        });

        egui::Panel::bottom("hint").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("💡 Тащи карточку за ⠿ в другой таб или в Inspector.");
            });
        });

        if self.state.show_floating_window {
            let mut open = self.state.show_floating_window;
            egui::Window::new("Плавающее окно")
                .open(&mut open)
                .resizable(true)
                .show(ui, |ui| {
                    ui.label("Отдельное окно.");
                });
            self.state.show_floating_window = open;
        }

        egui::CentralPanel::default().show(ui, |ui| {
            let mut viewer = VoxyTabViewer {
                state: &mut self.state,
                media: &mut self.media,
                theme: &self.theme,
            };
            DockArea::new(&mut self.dock)
                .style(Style::from_egui(ui.style()))
                .show_inside(ui, &mut viewer);
        });
    }
}
