use egui::{Color32, RichText, Ui};

use crate::media::{AudioStatus, MediaController};
use crate::voxy_ui::{VoxyTheme, VoxyUiExt};

#[derive(Clone, Debug)]
pub struct VoiceParticipant {
    pub name: String,
    pub volume: f32,
}

pub struct VoiceUiState {
    pub address: String,
    pub selected_channel: String,
    pub channels: Vec<String>,
    pub participants: Vec<VoiceParticipant>,
}

impl Default for VoiceUiState {
    fn default() -> Self {
        Self {
            address: "https://127.0.0.1:54321".to_string(),
            selected_channel: "General".into(),
            channels: vec!["General".into(), "Gaming".into(), "Music".into()],
            participants: vec![
                VoiceParticipant {
                    name: "Alice".into(),
                    volume: 0.8,
                },
                VoiceParticipant {
                    name: "Bob".into(),
                    volume: 1.0,
                },
                VoiceParticipant {
                    name: "Carol".into(),
                    volume: 0.6,
                },
            ],
        }
    }
}

impl VoiceUiState {
    pub fn ui(&mut self, ui: &mut Ui, media: &mut MediaController, theme: &VoxyTheme) {
        ui.heading("🎙 Голосовой канал");
        ui.label(&self.address);
        ui.separator();

        let status = media.audio_status();

        ui.horizontal(|ui| {
            ui.label("Канал:");
            egui::ComboBox::from_id_salt("voice_channel")
                .selected_text(&self.selected_channel)
                .show_ui(ui, |ui| {
                    for ch in &self.channels {
                        ui.selectable_value(&mut self.selected_channel, ch.clone(), ch);
                    }
                });
        });

        ui.add_space(6.0);

        ui.horizontal(|ui| {
            let (dot, text, color) = match status {
                AudioStatus::Disconnected => ("⚪", "Не подключено", Color32::GRAY),
                AudioStatus::Connecting => ("🟡", "Подключение…", Color32::YELLOW),
                AudioStatus::Connected => ("🟢", "Подключено", Color32::GREEN),
            };
            ui.label(RichText::new(dot).color(color));
            ui.label(RichText::new(text).color(color));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = match status {
                    AudioStatus::Disconnected => "🔌 Подключиться",
                    AudioStatus::Connecting => "⏳ Подключение…",
                    AudioStatus::Connected => "🔌 Отключиться",
                };
                let enabled = status != AudioStatus::Connecting;
                if ui.add_voxy_enabled(enabled, label, theme).clicked() {
                    match status {
                        AudioStatus::Disconnected => media.request_audio_connect(),
                        AudioStatus::Connected => media.disconnect_audio(),
                        AudioStatus::Connecting => {}
                    }
                }
            });
        });

        ui.add_space(10.0);
        ui.label(RichText::new("В комнате").strong());
        ui.separator();

        if self.participants.is_empty() {
            ui.weak("(никого нет)");
        } else {
            for p in &mut self.participants {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&p.name).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(
                            egui::Slider::new(&mut p.volume, 0.0..=1.0)
                                .show_value(false)
                                .clamping(egui::SliderClamping::Always),
                        );
                        ui.label("🔊");
                    });
                });
            }
        }
    }
}
