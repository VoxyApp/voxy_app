//! Player component — renders a media player with play/pause buttons,
//! skip back/forward, a progress slider that advances with time,
//! and a time label. Uses VoxyButton and VoxyPillSlider for consistent styling.

use egui::{Align, Layout};
use std::fmt::Write;
use voxy_common::str::StackStr;

use crate::voxy_ui::components::{VoxyButton, VoxyPillSlider};
use crate::voxy_ui::theme::VoxyTheme;

/// Player state stored in `AppState`.
#[derive(Clone, Debug)]
pub struct PlayerUiState {
    /// Seconds elapsed since playback started (or paused position).
    pub elapsed_secs: f64,
    /// Total duration of the media in seconds.
    pub duration_secs: f64,
    /// Whether playback is active.
    pub playing: bool,
    /// Whether the player is currently visible/active.
    pub visible: bool,
}

impl Default for PlayerUiState {
    fn default() -> Self {
        Self {
            elapsed_secs: Default::default(),
            duration_secs: 98.46,
            playing: Default::default(),
            visible: Default::default(),
        }
    }
}

impl PlayerUiState {
    /// Call once per frame when the player is visible.
    pub fn tick(&mut self, dt: f64) {
        if self.playing {
            if self.duration_secs > 0.0 {
                self.elapsed_secs = (self.elapsed_secs + dt).min(self.duration_secs);
                if self.elapsed_secs >= self.duration_secs {
                    self.elapsed_secs = self.duration_secs;
                    self.playing = false;
                }
            } else {
                // Unknown or infinite duration: keep advancing without clamping.
                self.elapsed_secs += dt;
            }
        }
    }

    pub fn toggle_play(&mut self) {
        if self.playing {
            self.playing = false;
        } else if self.duration_secs <= 0.0 || self.elapsed_secs < self.duration_secs {
            self.playing = true;
        }
    }

    pub fn skip_back(&mut self) {
        self.elapsed_secs = (self.elapsed_secs - 10.0).max(0.0);
    }

    pub fn skip_forward(&mut self) {
        if self.duration_secs > 0.0 {
            self.elapsed_secs = (self.elapsed_secs + 10.0).min(self.duration_secs);
        } else {
            self.elapsed_secs += 10.0;
        }
    }

    pub fn seek(&mut self, t: f64) {
        if self.duration_secs > 0.0 {
            self.elapsed_secs = t.clamp(0.0, self.duration_secs);
        } else {
            self.elapsed_secs = t.max(0.0);
        }
    }

    pub fn progress(&self) -> f32 {
        if self.duration_secs <= 0.0 {
            0.0
        } else {
            (self.elapsed_secs / self.duration_secs) as f32
        }
    }

    pub fn reset(&mut self) {
        self.elapsed_secs = 0.0;
        self.playing = false;
    }
}

/// Draw the player UI. Returns `true` if the player wants repaint (playing).
pub fn show_player_ui(ui: &mut egui::Ui, state: &mut PlayerUiState) -> bool {
    let theme = VoxyTheme::current(ui);

    // -- Title row --
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(
            egui::RichText::new("Video")
                .size(16.0)
                .strong()
                .color(theme.text_primary),
        );
    });

    ui.add_space(8.0);

    // -- Progress slider --
    let mut progress = (state.progress() * 100.0).clamp(0.0, 100.0);
    let slider_response = ui.add(
        VoxyPillSlider::new(&mut progress, 0.0..=100.0, "Progress")
            .suffix("%")
            .fill_color(theme.accent)
            .enabled(true),
    );

    if slider_response.changed() && state.duration_secs > 0.0 {
        let target_secs = (progress as f64 / 100.0) * state.duration_secs;
        state.seek(target_secs);
    }

    ui.add_space(6.0);

    // -- Time + controls row --
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;

        // time elapsed
        let mut elapsed_buf = StackStr::<16>::new();
        ui.label(
            egui::RichText::new(fmt_time(state.elapsed_secs, &mut elapsed_buf))
                .size(12.0)
                .color(theme.text_muted),
        );

        // skip back
        if ui
            .add(VoxyButton::new("<<").small())
            .on_hover_text("Back 10s")
            .clicked()
        {
            state.skip_back();
        }

        // play/pause
        let play_label = if state.playing { "||" } else { ">" };
        if ui
            .add(VoxyButton::new(play_label).small())
            .on_hover_text(if state.playing { "Pause" } else { "Play" })
            .clicked()
        {
            state.toggle_play();
        }

        // skip forward
        if ui
            .add(VoxyButton::new(">>").small())
            .on_hover_text("Forward 10s")
            .clicked()
        {
            state.skip_forward();
        }

        // duration
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut dur_buf = StackStr::<16>::new();
            ui.label(
                egui::RichText::new(fmt_time(state.duration_secs, &mut dur_buf))
                    .size(12.0)
                    .color(theme.text_muted),
            );
        });
    });

    state.playing
}

/// Format seconds as `M:SS` into a stack buffer without heap allocation.
fn fmt_time(secs: f64, buf: &mut StackStr<16>) -> &str {
    let s = secs.max(0.0) as i64;
    let m = s / 60;
    let s = s % 60;
    let _ = write!(buf, "{m}:{s:02}");
    buf.as_str()
}
