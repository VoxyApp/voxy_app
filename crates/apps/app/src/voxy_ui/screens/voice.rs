use egui::{RichText, Ui};

use crate::media::{AudioStatus, MediaController};
use crate::voxy_ui::VoxyTheme;
use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{
    PresenceStatus, VoxyButton, VoxyPillSlider, WaveformStyle, voxy_audio_waveform,
    voxy_avatar_group, voxy_presence_avatar, voxy_segmented_tabs, voxy_status_tag,
};
use crate::voxy_ui::theme::Palette;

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
    pub mic_samples: Vec<f32>,
    pub wave_style_idx: usize,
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
            mic_samples: vec![
                0.18, 0.34, 0.56, 0.42, 0.78, 0.64, 0.28, 0.86, 0.72, 0.48, 0.92, 0.68, 0.36,
                0.54, 0.82, 0.60, 0.30, 0.74, 0.50, 0.24, 0.66, 0.44, 0.22, 0.16,
            ],
            wave_style_idx: 0,
        }
    }
}

impl VoiceUiState {
    pub fn ui(&mut self, ui: &mut Ui, media: &mut MediaController) {
        let theme = VoxyTheme::current(ui);

        ui.horizontal(|ui| {
            let (ic_r, _) = ui.allocate_exact_size(egui::Vec2::splat(20.0), egui::Sense::hover());
            paint_icon(ui.painter(), ic_r, VoxyIcon::Mic, theme.accent);
            ui.heading("Голосовой канал");
            voxy_status_tag(ui, "OPUS 48kHz", Palette::BLUE_500);
            if media.audio_is_connected() {
                voxy_status_tag(ui, "LIVE", Palette::GREEN_600);
            }
        });
        ui.label(RichText::new(&self.address).small().color(theme.text_muted));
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

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                voxy_avatar_group(
                    ui,
                    &[
                        ("AL", PresenceStatus::Speaking),
                        ("BO", PresenceStatus::Online),
                        ("CA", PresenceStatus::Muted),
                    ],
                    26.0,
                    3,
                );
            });
        });

        ui.add_space(6.0);

        ui.horizontal(|ui| {
            let (dot_col, text) = match status {
                AudioStatus::Disconnected => (theme.text_muted, "Не подключено"),
                AudioStatus::Connecting => (theme.warning, "Подключение…"),
                AudioStatus::Connected => (theme.status_online, "Подключено"),
            };
            let (dot_r, _) = ui.allocate_exact_size(egui::Vec2::splat(10.0), egui::Sense::hover());
            ui.painter().circle_filled(dot_r.center(), 4.0, dot_col);
            ui.label(RichText::new(text).color(dot_col));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn = match status {
                    AudioStatus::Disconnected => VoxyButton::new("Подключиться").primary(),
                    AudioStatus::Connecting => VoxyButton::new("Подключение…").enabled(false),
                    AudioStatus::Connected => VoxyButton::new("Отключиться").danger(),
                };
                if ui.add(btn).clicked() {
                    match status {
                        AudioStatus::Disconnected => media.request_audio_connect(),
                        AudioStatus::Connected => media.disconnect_audio(),
                        AudioStatus::Connecting => {}
                    }
                }
            });
        });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Звуковая волна")
                    .small()
                    .color(theme.text_muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                voxy_segmented_tabs(
                    ui,
                    &mut self.wave_style_idx,
                    &[
                        (0, "Спектр", None),
                        (1, "Осциллограф", None),
                        (2, "Пики", None),
                    ],
                );
            });
        });
        ui.add_space(4.0);

        let style = match self.wave_style_idx {
            1 => WaveformStyle::SmoothOscilloscope,
            2 => WaveformStyle::StudioPeakMeter,
            _ => WaveformStyle::SymmetricBars,
        };
        voxy_audio_waveform(
            ui,
            &self.mic_samples,
            style,
            media.audio_is_connected(),
            44.0,
        );

        ui.add_space(10.0);
        ui.label(RichText::new("В комнате").strong());
        ui.separator();

        if self.participants.is_empty() {
            ui.weak("(никого нет)");
        } else {
            for (idx, p) in self.participants.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let initials: String = p.name.chars().take(2).collect();
                    let p_status = if idx == 0 && media.audio_is_connected() {
                        PresenceStatus::Speaking
                    } else {
                        PresenceStatus::Online
                    };
                    voxy_presence_avatar(ui, &initials, 28.0, p_status);
                    let mut pct = p.volume * 100.0;
                    if ui
                        .add(VoxyPillSlider::new(&mut pct, 0.0..=100.0, &p.name))
                        .changed()
                    {
                        p.volume = (pct / 100.0).clamp(0.0, 1.0);
                    }
                });
                ui.add_space(4.0);
            }
        }
    }
}
