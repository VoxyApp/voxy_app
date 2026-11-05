use egui_dock::{DockArea, DockState, Style, TabViewer};

use crate::media::MediaController;
use crate::video_ui::{VideoUiKind, VideoUiState};
use crate::voice_ui::VoiceUiState;

#[derive(Clone, PartialEq, Eq, Debug, Hash)]
enum Tab {
    Explorer,
    Editor(String),
    Inspector,
    Voice,
    Camera,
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
    camera: VideoUiState,
    screen: VideoUiState,
}

impl AppState {
    /// Без `video_stream` — stream приходит из `MediaController::poll()`
    /// в `VoxyApp::logic`, тогда и вызывается `video.replace_stream(...)`.
    pub fn new() -> Self {
        let mut state = Self {
            cards: Vec::new(),
            next_id: 1,
            dragging: None,
            show_floating_window: false,
            editor_counter: 0,
            voice: VoiceUiState::default(),
            camera: VideoUiState::new(VideoUiKind::Camera),
            screen: VideoUiState::new(VideoUiKind::Screen),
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

/// Viewer получает `media` — чтобы голосовой и видео-табы могли
/// дёргать `request_audio_connect` / `request_video_connect` / `disconnect_*`.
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
            Tab::Explorer => "📁 Explorer".into(),
            Tab::Editor(name) => format!("📝 {name}").into(),
            Tab::Inspector => "🔍 Inspector".into(),
            Tab::Voice => "🎙 Voice".into(),
            Tab::Camera => "🎥 Camera".into(),
            Tab::Screen => "🖥 Screen".into(),
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        match tab {
            Tab::Explorer => self.ui_explorer(ui),
            Tab::Editor(name) => self.ui_editor(ui, &name),
            Tab::Inspector => self.ui_inspector(ui),
            Tab::Voice => self.state.voice.ui(ui, self.media),
            Tab::Camera => self.state.camera.ui(ui, self.media),
            Tab::Screen => self.state.screen.ui(ui, self.media),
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

        if ui.button("➕ Добавить элемент").clicked() {
            let n = self.state.cards.len();
            self.state.spawn_card(Tab::Explorer, format!("Item #{n}"));
        }
        ui.add_space(6.0);

        let cards = self.state.cards_of(&Tab::Explorer);
        for card in cards {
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
            ui.weak("(пусто)");
        }
        for card in cards {
            draw_draggable_card(ui, self.state, &card, tab.clone());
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
            draw_draggable_card(ui, self.state, &card, Tab::Inspector);
        }
    }
}

fn draw_draggable_card(ui: &mut egui::Ui, state: &mut AppState, card: &Card, owner: Tab) {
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
                if ui.small_button("✖").clicked() {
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
                state.move_card(dragged_id, owner.clone());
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
    /// `new(address)` — без `video_stream`.
    /// `MediaController` создаётся сразу, но **не подключается**:
    /// подключение только по кнопке «Подключиться» / «Включить камеру».
    pub fn new(address: String) -> Self {
        let mut state = AppState::new();
        state.voice.address = address.clone();

        let mut dock = DockState::new(vec![Tab::Voice, Tab::Camera, Tab::Screen, Tab::Explorer]);
        let surface = dock.main_surface_mut();

        let [_explorer, right] = surface.split_right(
            egui_dock::NodeIndex::root(),
            0.25,
            vec![Tab::Editor("main.rs".into())],
        );
        let [_editor, _inspector] = surface.split_right(right, 0.65, vec![Tab::Inspector]);

        Self {
            state,
            dock,
            media: MediaController::spawn(address),
        }
    }
}

impl eframe::App for VoxyApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 1. Дренирует update-канал: обновляет audio/camera/screen статусы,
        //    копит готовые стримы в `camera_stream` / `screen_stream`.
        self.media.poll();

        // 2. UI читает кадры (если writer уже положил в watch).
        //    Возвращаемое значение не нужно: texture.update сам решает,
        //    когда `load_texture`/`set`.
        self.state.camera.tick(ctx);
        self.state.screen.tick(ctx);

        // 3. Стримы приходят один раз на «Ready» — attach ровно один раз.
        //    `take_*_stream()` забирает и обнуляет поле в контроллере,
        //    так что повторный вызов вернёт None.
        if let Some(stream) = self.media.take_camera_stream() {
            self.state.camera.attach(ctx, stream);
        }
        if let Some(stream) = self.media.take_screen_stream() {
            self.state.screen.attach(ctx, stream);
        }

        // 4. Dragging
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
                    if ui.button("Новый редактор").clicked() {
                        let name = format!("file_{}.rs", self.state.editor_counter);
                        self.state.editor_counter += 1;
                        let surface = self.dock.main_surface_mut();
                        surface.push_to_focused_leaf(Tab::Editor(name));
                    }
                    if ui.button("Выход").clicked() {
                        ui.send_viewport_cmd(egui::ViewportCommand::Close);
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
            };
            DockArea::new(&mut self.dock)
                .style(Style::from_egui(ui.style()))
                .show_inside(ui, &mut viewer);
        });
    }
}
