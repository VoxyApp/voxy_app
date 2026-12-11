use crate::media::{MediaController, VideoStatus};
use crate::voxy_ui::VoxyTheme;
use crate::voxy_ui::components::VoxyButton;
use crate::voxy_ui::components::video::VideoView;
use egui::{RichText, Ui};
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

    pub fn is_active(&self) -> bool {
        self.view.is_attached() || self.view.has_texture()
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

    pub fn has_texture(&self) -> bool {
        self.view.has_texture()
    }

    pub fn show_in_frame(&self, ui: &mut Ui) {
        self.view.show_in_frame(ui);
    }

    pub fn ui(&mut self, ui: &mut Ui, media: &mut MediaController) {
        voxy_common::alloc_scope!("screen::camera");
        let theme = VoxyTheme::current(ui);

        ui.heading("Камера");
        ui.separator();

        let status = media.camera_status();

        ui.horizontal(|ui| {
            let (dot, text, color) = match status {
                VideoStatus::Disconnected => ("●", "Не подключено", theme.text_muted),
                VideoStatus::Connecting => ("●", "Подключение…", theme.warning),
                VideoStatus::Connected => ("●", "Подключено", theme.status_online),
            };
            ui.label(RichText::new(dot).color(color));
            ui.label(RichText::new(text).color(color));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn = match status {
                    VideoStatus::Disconnected => VoxyButton::new("Включить камеру").primary(),
                    VideoStatus::Connecting => VoxyButton::new("Подключение…").enabled(false),
                    VideoStatus::Connected => VoxyButton::new("Отключить камеру").danger(),
                };
                if ui.add(btn).clicked() {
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
