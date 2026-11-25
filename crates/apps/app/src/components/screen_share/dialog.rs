use std::collections::HashMap;

use egui::{AsIdSalt, Color32, RichText};

use crate::components::video::VideoView;
use crate::voxy_ui::{VoxyTheme, VoxyUiExt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Native60,
    Native30,
    P1080_60,
    P1080_30,
    P720_60,
    P720_30,
}

impl Quality {
    pub const ALL: [Quality; 6] = [
        Quality::Native60,
        Quality::Native30,
        Quality::P1080_60,
        Quality::P1080_30,
        Quality::P720_60,
        Quality::P720_30,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Quality::Native60 => "Native @ 60",
            Quality::Native30 => "Native @ 30",
            Quality::P1080_60 => "1080p @ 60",
            Quality::P1080_30 => "1080p @ 30",
            Quality::P720_60 => "720p @ 60",
            Quality::P720_30 => "720p @ 30",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoSourceKind {
    Monitor,
    Window,
}

impl VideoSourceKind {
    pub fn icon(self) -> &'static str {
        match self {
            VideoSourceKind::Monitor => "🖥",
            VideoSourceKind::Window => "🪟",
        }
    }
    fn default_quality(self) -> Quality {
        match self {
            VideoSourceKind::Monitor => Quality::P1080_30,
            VideoSourceKind::Window => Quality::Native30,
        }
    }
}

#[derive(Debug, Clone)]
struct VideoSourceEntry {
    id: String,
    name: String,
    kind: VideoSourceKind,
    title: String,
    quality: Quality,
    locked: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioTrack {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub gain: f32,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioMode {
    All,
    Selected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioMix {
    Merged,
    Separate,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScreenAudioSettings {
    pub mode: AudioMode,
    pub mix: AudioMix,
    pub merged_title: String,
    pub merged_gain: f32,
    pub tracks: Vec<AudioTrack>,
}

impl ScreenAudioSettings {
    pub fn new_stub() -> Self {
        Self {
            mode: AudioMode::All,
            mix: AudioMix::Merged,
            merged_title: "Screen Audio".into(),
            merged_gain: 1.0,
            tracks: vec![
                AudioTrack {
                    id: "mic".into(),
                    name: "Микрофон".into(),
                    enabled: true,
                    gain: 1.0,
                    title: "Микрофон".into(),
                },
                AudioTrack {
                    id: "app:spotify".into(),
                    name: "Spotify".into(),
                    enabled: true,
                    gain: 1.0,
                    title: "Spotify".into(),
                },
                AudioTrack {
                    id: "app:chrome".into(),
                    name: "Chrome — YouTube".into(),
                    enabled: false,
                    gain: 1.0,
                    title: "Chrome".into(),
                },
                AudioTrack {
                    id: "app:firefox".into(),
                    name: "Firefox".into(),
                    enabled: false,
                    gain: 1.0,
                    title: "Firefox".into(),
                },
            ],
        }
    }
}

pub fn draw_audio_controls(ui: &mut egui::Ui, audio: &mut ScreenAudioSettings) -> bool {
    let mut changed = false;

    ui.horizontal(|ui| {
        if ui
            .selectable_value(&mut audio.mode, AudioMode::All, "Все звуки")
            .changed()
        {
            changed = true;
        }
        if ui
            .selectable_value(&mut audio.mode, AudioMode::Selected, "Конкретные")
            .changed()
        {
            changed = true;
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label("Режим:");
        if ui
            .selectable_value(&mut audio.mix, AudioMix::Merged, "Единый поток")
            .changed()
        {
            changed = true;
        }
        if ui
            .selectable_value(&mut audio.mix, AudioMix::Separate, "Разрозненные")
            .changed()
        {
            changed = true;
        }
    });
    ui.add_space(8.0);

    match (audio.mode, audio.mix) {
        (AudioMode::All, AudioMix::Merged) => {
            ui.horizontal(|ui| {
                ui.label("Название:");
                if ui
                    .add(egui::TextEdit::singleline(&mut audio.merged_title).desired_width(240.0))
                    .changed()
                {
                    changed = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Громкость:");
                if ui
                    .add(egui::Slider::new(&mut audio.merged_gain, 0.0..=2.0).show_value(true))
                    .changed()
                {
                    changed = true;
                }
            });
            ui.label(
                RichText::new("Все звуки системы микшируются в один поток.")
                    .small()
                    .weak(),
            );
        }
        (AudioMode::All, AudioMix::Separate) => {
            for track in audio.tracks.iter_mut() {
                track.enabled = true;
                ui.horizontal(|ui| {
                    ui.add_sized([180.0, 20.0], egui::Label::new(RichText::new(&track.name)));
                    if ui
                        .add(egui::TextEdit::singleline(&mut track.title).desired_width(180.0))
                        .changed()
                    {
                        changed = true;
                    }
                    if ui
                        .add(egui::Slider::new(&mut track.gain, 0.0..=2.0).show_value(true))
                        .changed()
                    {
                        changed = true;
                    }
                });
            }
        }
        (AudioMode::Selected, AudioMix::Merged) => {
            for track in audio.tracks.iter_mut() {
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut track.enabled, "").changed() {
                        changed = true;
                    }
                    ui.add_sized([220.0, 20.0], egui::Label::new(RichText::new(&track.name)));
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Общее название:");
                if ui
                    .add(egui::TextEdit::singleline(&mut audio.merged_title).desired_width(240.0))
                    .changed()
                {
                    changed = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Общая громкость:");
                if ui
                    .add(egui::Slider::new(&mut audio.merged_gain, 0.0..=2.0).show_value(true))
                    .changed()
                {
                    changed = true;
                }
            });
        }
        (AudioMode::Selected, AudioMix::Separate) => {
            for track in audio.tracks.iter_mut() {
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut track.enabled, "").changed() {
                        changed = true;
                    }
                    ui.add_sized([180.0, 20.0], egui::Label::new(RichText::new(&track.name)));
                    if ui
                        .add(egui::TextEdit::singleline(&mut track.title).desired_width(160.0))
                        .changed()
                    {
                        changed = true;
                    }
                    if ui
                        .add(egui::Slider::new(&mut track.gain, 0.0..=2.0).show_value(true))
                        .changed()
                    {
                        changed = true;
                    }
                });
            }
        }
    }
    changed
}

pub enum DialogAction {
    ToggleVideo { id: String, selected: bool },
    Commit(ScreenSharePlan),
    Cancel,
}

pub struct ScreenSharePlan {
    pub videos: Vec<VideoPlan>,
    pub audio: ScreenAudioSettings,
}

pub struct VideoPlan {
    pub source_id: String,
    pub source_kind: VideoSourceKind,
    pub title: String,
    pub quality: Quality,
}

pub struct ScreenShareDialogExp {
    open: bool,
    sources: Vec<VideoSourceEntry>,
    selected: Vec<String>,
    excluded: Vec<String>,
}

impl ScreenShareDialogExp {
    pub fn new() -> Self {
        Self {
            open: false,
            sources: Vec::new(),
            selected: Vec::new(),
            excluded: Vec::new(),
        }
    }

    /// `sources` — список от backend (Direct: полный; Wayland: один — уже
    /// выбранный через портал). `locked_ids` — те, что нельзя снять с выбора
    /// (Wayland: единственный активный стрим).
    pub fn open(&mut self, sources: Vec<(String, String, VideoSourceKind)>, locked_ids: &[String]) {
        self.open = true;
        self.sources = sources
            .into_iter()
            .map(|(id, name, kind)| VideoSourceEntry {
                locked: locked_ids.contains(&id),
                quality: kind.default_quality(),
                id,
                name,
                kind,
                title: String::new(),
            })
            .collect();
        self.selected = locked_ids.to_vec();
        self.excluded.clear();
    }

    pub fn reset_after_commit(&mut self) {
        self.selected.clear();
        self.excluded.clear();
        for s in &mut self.sources {
            s.title.clear();
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        previews: &HashMap<String, VideoView>,
        audio_draft: &mut ScreenAudioSettings,
        theme: &VoxyTheme,
    ) -> Option<DialogAction> {
        if !self.open {
            return None;
        }

        let mut action: Option<DialogAction> = None;
        let mut still_open = true;

        egui::Window::new("Демонстрация экрана")
            .open(&mut still_open)
            .resizable(true)
            .default_size([900.0, 720.0])
            .collapsible(false)
            .show(ctx, |ui| {
                self.draw_video_section(ui, previews, &mut action);
                ui.add_space(12.0);
                ui.separator();
                ui.heading("🔊 Аудио");
                ui.separator();
                draw_audio_controls(ui, audio_draft);
                ui.add_space(12.0);
                ui.separator();
                self.draw_footer(ui, audio_draft, &mut action, theme);
            });

        if !still_open && action.is_none() {
            action = Some(DialogAction::Cancel);
        }

        let close = matches!(
            action,
            Some(DialogAction::Cancel) | Some(DialogAction::Commit(_))
        );
        self.open = still_open && !close;

        action
    }

    fn draw_video_section(
        &mut self,
        ui: &mut egui::Ui,
        previews: &HashMap<String, VideoView>,
        action: &mut Option<DialogAction>,
    ) {
        ui.heading("📺 Видео");
        ui.separator();

        let Self {
            sources, selected, ..
        } = self;
        if sources.is_empty() {
            ui.colored_label(Color32::YELLOW, "Нет доступных источников.");
            return;
        }

        let mut toggled: Option<(String, bool)> = None;

        egui::ScrollArea::vertical()
            .id_salt("share_video_grid")
            .max_height(420.0)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    for source in sources.iter_mut() {
                        let is_selected = selected.contains(&source.id);
                        draw_video_tile(ui, source, is_selected, previews, &mut toggled);
                    }
                });
            });

        if let Some((id, sel)) = toggled {
            if sel && !selected.contains(&id) {
                selected.push(id.clone());
            } else if !sel {
                selected.retain(|x| x != &id);
            }
            *action = Some(DialogAction::ToggleVideo { id, selected: sel });
        }
    }

    fn draw_footer(
        &mut self,
        ui: &mut egui::Ui,
        audio: &ScreenAudioSettings,
        action: &mut Option<DialogAction>,
        theme: &VoxyTheme,
    ) {
        let can_start = !self.selected.is_empty();

        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_voxy_primary_enabled(can_start, "▶ Стримить", theme)
                    .clicked()
                {
                    *action = Some(DialogAction::Commit(self.build_plan(audio)));
                }
                if ui.add_voxy_button("Отмена", theme).clicked() {
                    *action = Some(DialogAction::Cancel);
                }
            });
        });

        if !can_start {
            ui.label(
                RichText::new("Выберите хотя бы один экран.")
                    .small()
                    .color(Color32::YELLOW),
            );
        }
    }

    fn build_plan(&self, audio: &ScreenAudioSettings) -> ScreenSharePlan {
        let videos: Vec<VideoPlan> = self
            .selected
            .iter()
            .filter_map(|id| {
                self.sources
                    .iter()
                    .find(|s| &s.id == id)
                    .map(|s| VideoPlan {
                        source_id: s.id.clone(),
                        source_kind: s.kind,
                        title: if s.title.is_empty() {
                            s.name.clone()
                        } else {
                            s.title.clone()
                        },
                        quality: s.quality,
                    })
            })
            .collect();

        ScreenSharePlan {
            videos,
            audio: audio.clone(),
        }
    }
}

impl Default for ScreenShareDialogExp {
    fn default() -> Self {
        Self::new()
    }
}

const TILE_W: f32 = 240.0;
const TILE_H: f32 = 210.0;
const TILE_PAD: f32 = 6.0;
const PREVIEW_H: f32 = 110.0;

fn draw_video_tile(
    ui: &mut egui::Ui,
    source: &mut VideoSourceEntry,
    is_selected: bool,
    previews: &HashMap<String, VideoView>,
    toggled: &mut Option<(String, bool)>,
) {
    let tile_size = egui::vec2(TILE_W, TILE_H);
    let (rect, _) = ui.allocate_exact_size(tile_size, egui::Sense::hover());

    let bg_click = if source.locked {
        None
    } else {
        Some(ui.interact(
            rect,
            ui.id().with(("video_tile", source.id.as_str())),
            egui::Sense::click(),
        ))
    };

    let (fill, stroke) = if is_selected {
        (
            ui.visuals().selection.bg_fill.linear_multiply(0.15),
            egui::Stroke::new(2.0, ui.visuals().selection.stroke.color),
        )
    } else {
        (ui.visuals().extreme_bg_color, ui.visuals().window_stroke)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, fill);
    painter.rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Inside);

    if let Some(bg) = &bg_click {
        if bg.hovered() && !is_selected {
            painter.rect_stroke(
                rect,
                4.0,
                egui::Stroke::new(1.0, ui.visuals().widgets.hovered.bg_stroke.color),
                egui::StrokeKind::Inside,
            );
        }
    }

    let inner = rect.shrink(TILE_PAD);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_width(inner.width());

    let preview_size = egui::vec2(inner.width(), PREVIEW_H);
    if let Some(prev) = previews.get(&source.id) {
        if prev.has_texture() {
            egui::Frame::NONE
                .inner_margin(egui::Margin::ZERO)
                .show(&mut child, |ui| {
                    ui.set_max_height(PREVIEW_H);
                    prev.show(ui);
                });
        } else {
            draw_placeholder(&mut child, preview_size, &source.name, source.kind);
        }
    } else {
        draw_placeholder(&mut child, preview_size, &source.name, source.kind);
    }

    child.add_space(4.0);
    draw_editable_title(
        &mut child,
        ("name_edit", source.id.as_str()),
        &mut source.title,
        &source.name,
        f32::INFINITY,
    );

    child.add_space(4.0);
    child.horizontal(|ui| {
        let mut sel = is_selected;
        if source.locked {
            ui.add_enabled(false, egui::Checkbox::without_text(&mut sel));
            ui.label(RichText::new("зафиксирован").small().weak());
        } else if ui.checkbox(&mut sel, "").changed() {
            *toggled = Some((source.id.clone(), sel));
        }
        ui.label(RichText::new(source.kind.icon()).size(11.0).weak());

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::ComboBox::from_id_salt(("share_quality", &source.id))
                .width(110.0)
                .selected_text(source.quality.label())
                .show_ui(ui, |ui| {
                    for q in Quality::ALL {
                        ui.selectable_value(&mut source.quality, q, q.label());
                    }
                });
        });
    });

    if let Some(bg) = bg_click {
        if bg.clicked() && toggled.is_none() {
            *toggled = Some((source.id.clone(), !is_selected));
        }
    }
}

pub fn draw_editable_title(
    ui: &mut egui::Ui,
    id_source: impl AsIdSalt,
    title: &mut String,
    placeholder: &str,
    desired_width: f32,
) {
    let edit_id = ui.make_persistent_id(id_source);
    let bg_idx = ui.painter().add(egui::Shape::Noop);

    let resp = ui.add(
        egui::TextEdit::singleline(title)
            .id(edit_id)
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 2)))
            .hint_text(placeholder)
            .desired_width(desired_width),
    );

    let visuals = ui.visuals();

    if resp.has_focus() {
        ui.painter().set(
            bg_idx,
            egui::Shape::Vec(vec![
                egui::Shape::rect_filled(resp.rect.expand(1.0), 4.0, visuals.extreme_bg_color),
                egui::Shape::rect_stroke(
                    resp.rect.expand(1.0),
                    4.0,
                    visuals.selection.stroke,
                    egui::StrokeKind::Outside,
                ),
            ]),
        );
    } else if resp.hovered() {
        ui.painter().set(
            bg_idx,
            egui::Shape::Vec(vec![
                egui::Shape::rect_filled(
                    resp.rect.expand(1.0),
                    4.0,
                    visuals.widgets.hovered.weak_bg_fill,
                ),
                egui::Shape::rect_stroke(
                    resp.rect.expand(1.0),
                    4.0,
                    visuals.widgets.hovered.bg_stroke,
                    egui::StrokeKind::Outside,
                ),
            ]),
        );
    }
}

pub fn draw_placeholder(ui: &mut egui::Ui, size: egui::Vec2, name: &str, kind: VideoSourceKind) {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 4.0, ui.visuals().faint_bg_color);
    painter.rect_stroke(
        rect,
        4.0,
        ui.visuals().window_stroke,
        egui::StrokeKind::Inside,
    );

    let center = rect.center();
    painter.text(
        center - egui::vec2(0.0, 10.0),
        egui::Align2::CENTER_CENTER,
        kind.icon(),
        egui::FontId::proportional(32.0),
        ui.visuals().weak_text_color(),
    );
    painter.text(
        center + egui::vec2(0.0, 20.0),
        egui::Align2::CENTER_CENTER,
        name,
        egui::FontId::proportional(11.0),
        ui.visuals().weak_text_color(),
    );
}
