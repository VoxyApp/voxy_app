use crate::components::video::{VideoReader, VideoTexture, VideoWriter, VideoWriterHandle};
use egui::Ui;
use lib_media::video::kind::VideoStream;

/// Переиспользуемый виджет: `VideoStream` → `VideoTexture` → `ui`.
///
/// Используется:
///   - в `camera_ui` — единственный экземпляр для камеры,
///   - в `screen_ui` — N экземпляров (live-превью, при будущем pipeline).
pub struct VideoView {
    reader: Option<VideoReader>,
    texture: VideoTexture,
    _writer: Option<VideoWriterHandle>,
}

impl VideoView {
    pub fn new() -> Self {
        Self {
            reader: None,
            texture: VideoTexture::new(),
            _writer: None,
        }
    }

    pub fn attach(&mut self, ctx: &egui::Context, stream: VideoStream) {
        let (writer, reader) = VideoWriter::new(ctx.clone(), stream);
        self._writer = Some(writer.spawn());
        self.reader = Some(reader);
    }

    pub fn detach(&mut self) {
        self._writer = None;
        self.reader = None;
    }

    pub fn tick(&mut self, ctx: &egui::Context) -> bool {
        let Some(reader) = &mut self.reader else {
            return false;
        };
        let Some(frame) = reader.try_take() else {
            return false;
        };
        self.texture.update(ctx, &frame)
    }

    /// `true` — уже есть `VideoStream` (writer запущен).
    /// `false` — виджет ещё не подключён к шине.
    pub fn is_attached(&self) -> bool {
        self._writer.is_some()
    }

    pub fn has_texture(&self) -> bool {
        self.texture.texture_id().is_some()
    }

    pub fn show(&self, ui: &mut Ui) {
        self.texture.show(ui);
    }

    pub fn show_in_frame(&self, ui: &mut Ui) {
        egui::Frame::NONE
            .fill(ui.visuals().extreme_bg_color)
            .inner_margin(egui::Margin::same(4))
            .show(ui, |ui| {
                self.texture.show(ui);
            });
    }
}

impl Default for VideoView {
    fn default() -> Self {
        Self::new()
    }
}
