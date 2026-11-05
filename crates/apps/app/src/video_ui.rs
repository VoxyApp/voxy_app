use crate::{
    components::video::{VideoReader, VideoTexture, VideoWriter, VideoWriterHandle},
    media::{MediaController, VideoStatus},
};
use egui::{Color32, RichText, Ui};
use lib_media::video::kind::VideoStream;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VideoUiKind {
    Camera,
    Screen,
}

impl VideoUiKind {
    fn heading(self) -> &'static str {
        match self {
            VideoUiKind::Camera => "🎥 Камера",
            VideoUiKind::Screen => "🖥 Экран",
        }
    }

    fn connect_label(self) -> &'static str {
        match self {
            VideoUiKind::Camera => "📷 Включить камеру",
            VideoUiKind::Screen => "🖥 Включить экран",
        }
    }

    fn disconnect_label(self) -> &'static str {
        match self {
            VideoUiKind::Camera => "📷 Отключить камеру",
            VideoUiKind::Screen => "🖥 Отключить экран",
        }
    }

    fn empty_label(self) -> &'static str {
        match self {
            VideoUiKind::Camera => "(нет видео)",
            VideoUiKind::Screen => "(нет захвата)",
        }
    }
}

pub struct VideoUiState {
    kind: VideoUiKind,
    reader: Option<VideoReader>,
    texture: VideoTexture,
    _writer: Option<VideoWriterHandle>,
}

impl VideoUiState {
    pub fn new(kind: VideoUiKind) -> Self {
        Self {
            kind,
            reader: None,
            texture: VideoTexture::new(),
            _writer: None,
        }
    }

    /// `logic()` вызывает после `poll()`. Стартует writer-поток,
    /// который подписан на шину.
    pub fn attach(&mut self, ctx: &egui::Context, stream: VideoStream) {
        let (writer, reader) = VideoWriter::new(ctx.clone(), stream);
        self._writer = Some(writer.spawn());
        self.reader = Some(reader);
    }

    pub fn detach(&mut self) {
        // Drop writer-handle → фоновый поток получит Err от recv() → выйдет.
        self._writer = None;
        self.reader = None;
    }

    /// `logic()` вызывает каждый кадр. Читает кадр из watch (если есть).
    /// Возвращает `true`, если текстура обновилась.
    pub fn tick(&mut self, ctx: &egui::Context) -> bool {
        let Some(reader) = &mut self.reader else {
            return false;
        };
        let Some(frame) = reader.try_take() else {
            return false;
        };
        self.texture.update(ctx, &frame)
    }

    pub fn ui(&mut self, ui: &mut Ui, media: &mut MediaController) {
        ui.heading(self.kind.heading());
        ui.separator();

        let status = match self.kind {
            VideoUiKind::Camera => media.camera_status(),
            VideoUiKind::Screen => media.screen_status(),
        };

        ui.horizontal(|ui| {
            let (dot, text, color) = match status {
                VideoStatus::Disconnected => ("⚪", "Не подключено", Color32::GRAY),
                VideoStatus::Connecting => ("🟡", "Подключение…", Color32::YELLOW),
                VideoStatus::Connected => ("🟢", "Подключено", Color32::GREEN),
            };
            ui.label(RichText::new(dot).color(color));
            ui.label(RichText::new(text).color(color));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = match status {
                    VideoStatus::Disconnected => self.kind.connect_label(),
                    VideoStatus::Connecting => "⏳ Подключение…",
                    VideoStatus::Connected => self.kind.disconnect_label(),
                };
                let enabled = status != VideoStatus::Connecting;
                if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                    match (self.kind, status) {
                        (VideoUiKind::Camera, VideoStatus::Disconnected) => {
                            media.request_camera_connect()
                        }
                        (VideoUiKind::Camera, VideoStatus::Connected) => {
                            media.disconnect_camera();
                            self.detach();
                        }
                        (VideoUiKind::Screen, VideoStatus::Disconnected) => {
                            media.request_screen_connect()
                        }
                        (VideoUiKind::Screen, VideoStatus::Connected) => {
                            media.disconnect_screen();
                            self.detach();
                        }
                        (_, VideoStatus::Connecting) => {}
                    }
                }
            });
        });

        ui.add_space(8.0);

        if self.reader.is_none() {
            ui.weak(self.kind.empty_label());
            return;
        }

        if self.texture.texture_id().is_none() {
            ui.weak("(ожидание кадров…)");
            return;
        }

        if let Some((w, h)) = self.texture.size() {
            ui.label(format!("{w}×{h}"));
            ui.separator();
        }

        egui::Frame::NONE
            .fill(ui.visuals().extreme_bg_color)
            .inner_margin(egui::Margin::same(4))
            .show(ui, |ui| {
                self.texture.show(ui);
            });
    }
}
