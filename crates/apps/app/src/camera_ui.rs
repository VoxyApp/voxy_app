use crate::components::video::VideoView;
use crate::media::{MediaController, VideoStatus};
use crate::voxy_ui::{VoxyTheme, VoxyUiExt};
use egui::{Color32, RichText, Ui};
use lib_media::video::kind::VideoStream;

pub struct CameraUiState {
    view: VideoView,
}

impl CameraUiState {
    pub fn new() -> Self {
        Self {
            view: VideoView::new(),
        }
    }

    pub fn attach(&mut self, ctx: &egui::Context, stream: VideoStream) {
        self.view.attach(ctx, stream);
    }

    pub fn detach(&mut self) {
        self.view.detach();
    }

    pub fn tick(&mut self, ctx: &egui::Context) -> bool {
        self.view.tick(ctx)
    }

    pub fn ui(&mut self, ui: &mut Ui, media: &mut MediaController, theme: &VoxyTheme) {
        ui.heading("🎥 Камера");
        ui.separator();

        let status = media.camera_status();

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
                    VideoStatus::Disconnected => "📷 Включить камеру",
                    VideoStatus::Connecting => "⏳ Подключение…",
                    VideoStatus::Connected => "📷 Отключить камеру",
                };
                let enabled = status != VideoStatus::Connecting;
                if ui.add_voxy_enabled(enabled, label, theme).clicked() {
                    match status {
                        VideoStatus::Disconnected => media.request_camera_connect(),
                        VideoStatus::Connected => {
                            media.disconnect_camera();
                            self.detach();
                        }
                        VideoStatus::Connecting => {}
                    }
                }
            });
        });

        ui.add_space(8.0);

        if !self.view.has_texture() {
            ui.weak("(нет видео)");
            return;
        }

        self.view.show_in_frame(ui);
    }
}

impl Default for CameraUiState {
    fn default() -> Self {
        Self::new()
    }
}
