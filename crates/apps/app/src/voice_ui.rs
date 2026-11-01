use egui::{Color32, RichText, Ui};
use lib_utils::runtime::tokio; // твой алиас: tokio_with_wasm на wasm, tokio на нативе
use tokio::task::JoinHandle;

#[derive(Clone, Debug)]
pub struct VoiceParticipant {
    pub name: String,
    pub volume: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VoiceStatus {
    Disconnected,
    Connecting,
    Connected,
}

pub struct VoiceUiState {
    pub address: String,
    pub status: VoiceStatus,
    pub selected_channel: String,
    pub channels: Vec<String>,
    pub participants: Vec<VoiceParticipant>,
    audio_handle: Option<JoinHandle<()>>,
}

impl Default for VoiceUiState {
    fn default() -> Self {
        Self {
            address: "https://192.168.0.151:54321".to_string(),
            status: VoiceStatus::Disconnected,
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
            audio_handle: None,
        }
    }
}

impl VoiceUiState {
    fn start_audio(&mut self) {
        if self.audio_handle.is_some() {
            return;
        }
        self.status = VoiceStatus::Connecting;

        let address = self.address.clone();
        let handle = tokio::spawn(async {
            if let Err(e) = crate::audio::run_audio(address).await {
                tracing::error!("audio error: {e}");
            }
        });

        self.audio_handle = Some(handle);
        self.status = VoiceStatus::Connected;
    }

    fn stop_audio(&mut self) {
        if let Some(handle) = self.audio_handle.take() {
            handle.abort();
        }
        self.status = VoiceStatus::Disconnected;
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        ui.heading("🎙 Голосовой канал");
        ui.label(&self.address);
        ui.separator();

        // --- Канал ---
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

        // --- Статус + кнопка ---
        ui.horizontal(|ui| {
            let (dot, text, color) = match self.status {
                VoiceStatus::Disconnected => ("⚪", "Не подключено", Color32::GRAY),
                VoiceStatus::Connecting => ("🟡", "Подключение…", Color32::YELLOW),
                VoiceStatus::Connected => ("🟢", "Подключено", Color32::GREEN),
            };
            ui.label(RichText::new(dot).color(color));
            ui.label(RichText::new(text).color(color));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = match self.status {
                    VoiceStatus::Disconnected => "🔌 Подключиться",
                    VoiceStatus::Connecting => "⏳ Подключение…",
                    VoiceStatus::Connected => "🔌 Отключиться",
                };
                let enabled = self.status != VoiceStatus::Connecting;
                if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                    match self.status {
                        VoiceStatus::Disconnected => self.start_audio(),
                        VoiceStatus::Connected => self.stop_audio(),
                        VoiceStatus::Connecting => {}
                    }
                }
            });
        });

        ui.add_space(10.0);

        // --- Участники ---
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

        ui.add_space(8.0);
        ui.label(
            RichText::new("💡 Подключение запускает реальный аудиопоток.")
                .small()
                .weak(),
        );
    }
}
