use std::collections::HashMap;

use egui::{Color32, Rect, RichText, Sense, Stroke, Ui};

use crate::components::screen_share::{
    DialogAction, Quality, ScreenAudioSettings, ScreenShareDialogExp, VideoSourceKind,
    draw_audio_controls, draw_editable_title, draw_placeholder,
};
use crate::components::video::VideoView;
use crate::media::{MediaController, VideoStatus};

const GRID_GAP: f32 = 8.0;
const MIN_COL_W: f32 = 280.0;
const MIN_TILE_H: f32 = 180.0;
const MAX_TILE_H: f32 = 900.0;
const TILE_H_QUANT: f32 = 20.0;
const RESIZE_CORNER: f32 = 18.0;
const PORTAL_SOURCE_ID: &str = "wayland:current";

fn is_wayland_session() -> bool {
    std::env::var("XDG_SESSION_TYPE")
        .map(|v| v.eq_ignore_ascii_case("wayland"))
        .unwrap_or(false)
        || std::env::var("WAYLAND_DISPLAY").is_ok()
}

pub struct ScreenUiState {
    phase: Phase,
    dialog: ScreenShareDialogExp,
    audio: ScreenAudioSettings,
    audio_draft: ScreenAudioSettings,
    previews: HashMap<String, VideoView>,
    live: Vec<LiveShare>,
    dragging_live_idx: Option<usize>,
}

enum Phase {
    Idle,
    /// Wayland: портал открыт, ждём `take_screen_stream`.
    Discovering,
    /// Picker открыт. На Wayland `previews` уже содержит live-превью.
    Picking,
    Live,
}

struct LiveShare {
    title: String,
    original_title: String,
    source_id: String,
    source_kind: VideoSourceKind,
    view: VideoView,
    col_span: usize,
    height: f32,
    quality_committed: Quality,
    quality_draft: Quality,
    media_backed: bool,
}

impl ScreenUiState {
    pub fn new() -> Self {
        let audio = ScreenAudioSettings::new_stub();
        let audio_draft = audio.clone();
        Self {
            phase: Phase::Idle,
            dialog: ScreenShareDialogExp::new(),
            audio,
            audio_draft,
            previews: HashMap::new(),
            live: Vec::new(),
            dragging_live_idx: None,
        }
    }

    fn has_unsaved_changes(&self) -> bool {
        self.audio != self.audio_draft
            || self
                .live
                .iter()
                .any(|s| s.quality_draft != s.quality_committed)
    }

    fn save_draft(&mut self) {
        self.audio = self.audio_draft.clone();
        for s in &mut self.live {
            s.quality_committed = s.quality_draft;
        }
        tracing::info!("screen_ui: settings saved");
    }

    fn reset_draft(&mut self) {
        self.audio_draft = self.audio.clone();
        for s in &mut self.live {
            s.quality_draft = s.quality_committed;
        }
    }

    pub fn tick(&mut self, ctx: &egui::Context, media: &mut MediaController) {
        // Wayland: ждём stream от портала, потом открываем picker с live-превью.
        if matches!(self.phase, Phase::Discovering) {
            if let Some(stream) = media.take_screen_stream() {
                let mut view = VideoView::new();
                view.attach(ctx, stream);
                self.previews.insert(PORTAL_SOURCE_ID.into(), view);

                self.dialog.open(
                    vec![(
                        PORTAL_SOURCE_ID.into(),
                        "Screen (portal)".into(),
                        VideoSourceKind::Monitor,
                    )],
                    &[PORTAL_SOURCE_ID.into()],
                );
                self.phase = Phase::Picking;
                tracing::info!("screen_ui: wayland — stream attached, picker opened");
            }
            // Не тикаем preview/live — ещё нечего.
            return;
        }

        // X11/Direct: pipeline стартовал после Commit, первый stream → live tile.
        if matches!(self.phase, Phase::Live) {
            if let Some(stream) = media.take_screen_stream() {
                if let Some(share) = self
                    .live
                    .iter_mut()
                    .find(|s| s.media_backed && !s.view.is_attached())
                {
                    share.view.attach(ctx, stream);
                    tracing::info!(source_id = %share.source_id,
                        "screen_ui: attached live stream");
                }
            }
        }

        for view in self.previews.values_mut() {
            view.tick(ctx);
        }
        for share in &mut self.live {
            share.view.tick(ctx);
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, media: &mut MediaController) {
        match self.phase {
            Phase::Idle => self.ui_idle(ui, media),
            Phase::Discovering => self.ui_discovering(ui, media),
            Phase::Picking => self.ui_picking(ui),
            Phase::Live => self.ui_live(ui, media),
        }

        if matches!(self.phase, Phase::Picking) {
            if let Some(action) = self
                .dialog
                .show(ui.ctx(), &self.previews, &mut self.audio_draft)
            {
                self.handle_action(action, media);
            }
        }
    }

    fn ui_idle(&mut self, ui: &mut Ui, media: &mut MediaController) {
        ui.heading("🖥 Экран");
        ui.separator();
        ui.label("Демонстрация не запущена.");
        ui.add_space(8.0);

        if ui.button("▶ Начать демонстрацию").clicked() {
            self.audio_draft = self.audio.clone();
            if is_wayland_session() {
                media.request_screen_connect();
                self.phase = Phase::Discovering;
            } else {
                // Direct: picker со списком-заглушкой. Реальный enumerate — отдельный этап.
                let sources = vec![
                    (
                        "monitor:0".into(),
                        "Monitor 1 (1920×1080)".into(),
                        VideoSourceKind::Monitor,
                    ),
                    (
                        "monitor:1".into(),
                        "Monitor 2 (2560×1440)".into(),
                        VideoSourceKind::Monitor,
                    ),
                    (
                        "window:0x400001".into(),
                        "Chrome — YouTube".into(),
                        VideoSourceKind::Window,
                    ),
                    (
                        "window:0x400002".into(),
                        "Spotify".into(),
                        VideoSourceKind::Window,
                    ),
                    (
                        "window:0x400003".into(),
                        "Visual Studio Code".into(),
                        VideoSourceKind::Window,
                    ),
                ];
                self.dialog.open(sources, &[]);
                self.phase = Phase::Picking;
            }
        }
    }

    fn ui_discovering(&mut self, ui: &mut Ui, media: &mut MediaController) {
        ui.heading("🖥 Экран");
        ui.separator();

        let status = media.screen_status();
        match status {
            VideoStatus::Disconnected => {
                ui.colored_label(Color32::LIGHT_RED, "Не удалось открыть портал.");
                ui.add_space(6.0);
                if ui.button("🔄 Попробовать снова").clicked() {
                    media.request_screen_connect();
                }
                if ui.button("Отмена").clicked() {
                    self.phase = Phase::Idle;
                }
            }
            _ => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Выберите экран в системном диалоге…");
                });
                ui.add_space(6.0);
                if ui.button("Отмена").clicked() {
                    media.disconnect_screen();
                    self.phase = Phase::Idle;
                }
            }
        }

        ui.add_space(4.0);
        ui.label(
            RichText::new("Wayland: список экранов доступен только через системный диалог.")
                .small()
                .weak(),
        );
    }

    fn ui_picking(&mut self, ui: &mut Ui) {
        ui.heading("🖥 Экран");
        ui.separator();
        ui.weak("Настройка демонстрации…");
    }

    fn ui_live(&mut self, ui: &mut Ui, media: &mut MediaController) {
        ui.heading("🖥 Экран");
        ui.separator();

        let has_media = self.live.iter().any(|s| s.media_backed);
        if has_media {
            let status = media.screen_status();
            ui.horizontal(|ui| {
                let (dot, text, color) = match status {
                    VideoStatus::Disconnected => ("⚪", "Не подключено", Color32::GRAY),
                    VideoStatus::Connecting => ("🟡", "Подключение…", Color32::YELLOW),
                    VideoStatus::Connected => ("🟢", "Подключено", Color32::GREEN),
                };
                ui.label(RichText::new(dot).color(color));
                ui.label(RichText::new(text).color(color));
            });
            ui.add_space(4.0);
        }

        ui.horizontal(|ui| {
            if ui.button("⏹ Остановить всё").clicked() {
                if has_media {
                    media.disconnect_screen();
                }
                self.live.clear();
                self.previews.clear();
                self.audio = ScreenAudioSettings::new_stub();
                self.audio_draft = self.audio.clone();
                self.dragging_live_idx = None;
                self.phase = Phase::Idle;
                return;
            }
        });

        ui.add_space(8.0);

        if self.has_unsaved_changes() {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("● Несохранённые изменения")
                        .color(Color32::YELLOW)
                        .small(),
                );
                if ui
                    .button("💾 Сохранить")
                    .on_hover_text("Применить к стриму")
                    .clicked()
                {
                    self.save_draft();
                }
                if ui
                    .button("↺ Отменить")
                    .on_hover_text("Вернуть сохранённые настройки")
                    .clicked()
                {
                    self.reset_draft();
                }
            });
            ui.add_space(4.0);
        }

        egui::CollapsingHeader::new("🔊 Аудио")
            .default_open(true)
            .show(ui, |ui| {
                draw_audio_controls(ui, &mut self.audio_draft);
            });

        ui.add_space(8.0);

        if self.live.is_empty() {
            ui.weak("(нет активных экранов)");
            return;
        }

        self.ui_live_grid(ui, media);
    }

    fn ui_live_grid(&mut self, ui: &mut Ui, media: &mut MediaController) {
        let avail = ui.available_width();
        let max_cols = (((avail + GRID_GAP) / (MIN_COL_W + GRID_GAP)).floor() as usize).max(1);
        let col_width = ((avail - (max_cols as f32 - 1.0) * GRID_GAP) / max_cols as f32).max(80.0);

        let origin = ui.cursor().min;
        let mut x = origin.x;
        let mut y = origin.y;
        let row_x = origin.x;
        let mut row_h = 0.0_f32;
        let mut col = 0_usize;

        let n = self.live.len();
        let dragging = self.dragging_live_idx;
        let pointer_released = ui.input(|i| i.pointer.any_released());

        let mut to_stop: Option<usize> = None;
        let mut drag_started: Option<usize> = None;
        let mut drop_target: Option<usize> = None;

        for idx in 0..n {
            let mut span = self.live[idx].col_span.clamp(1, max_cols);
            let mut tile_h = self.live[idx].height;
            let mut tile_w = col_width * span as f32 + GRID_GAP * (span.saturating_sub(1)) as f32;

            if col + span > max_cols && col > 0 {
                x = row_x;
                y += row_h + GRID_GAP;
                col = 0;
                row_h = 0.0;
            }

            let mut tile_rect = Rect::from_min_size(egui::pos2(x, y), egui::vec2(tile_w, tile_h));
            ui.allocate_rect(tile_rect, Sense::hover());

            let corner_rect = Rect::from_min_size(
                tile_rect.max - egui::vec2(RESIZE_CORNER, RESIZE_CORNER),
                egui::vec2(RESIZE_CORNER, RESIZE_CORNER),
            );
            let resize_id = ui.id().with(("resize", idx));
            let resize_resp = ui.interact(corner_rect, resize_id, Sense::drag());

            if resize_resp.hovered() || resize_resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
            }

            if resize_resp.dragged() {
                if let Some(cursor) = ui.input(|i| i.pointer.interact_pos()) {
                    let new_w = (cursor.x - tile_rect.min.x).max(80.0);
                    let new_h = (cursor.y - tile_rect.min.y).max(MIN_TILE_H);
                    let max_span = max_cols.saturating_sub(col).max(1);
                    let new_span = (((new_w + GRID_GAP) / (col_width + GRID_GAP)).round() as usize)
                        .clamp(1, max_span);
                    let new_h_quant = ((new_h / TILE_H_QUANT).round() * TILE_H_QUANT)
                        .clamp(MIN_TILE_H, MAX_TILE_H);

                    span = new_span;
                    tile_h = new_h_quant;
                    tile_w = col_width * span as f32 + GRID_GAP * (span.saturating_sub(1)) as f32;

                    self.live[idx].col_span = span;
                    self.live[idx].height = tile_h;
                    tile_rect = Rect::from_min_size(tile_rect.min, egui::vec2(tile_w, tile_h));
                }
            }

            let is_dragging = dragging == Some(idx);
            let is_target =
                dragging.is_some() && dragging != Some(idx) && ui.rect_contains_pointer(tile_rect);

            let (bg_fill, bg_stroke) = if is_dragging {
                (
                    ui.visuals().widgets.active.weak_bg_fill,
                    Stroke::new(2.0, ui.visuals().widgets.active.bg_stroke.color),
                )
            } else if is_target {
                (
                    ui.visuals().selection.bg_fill.linear_multiply(0.2),
                    Stroke::new(2.0, ui.visuals().selection.stroke.color),
                )
            } else {
                (ui.visuals().extreme_bg_color, ui.visuals().window_stroke)
            };
            ui.painter().rect_filled(tile_rect, 6.0, bg_fill);
            ui.painter()
                .rect_stroke(tile_rect, 6.0, bg_stroke, egui::StrokeKind::Inside);

            let inner = tile_rect.shrink(6.0);
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(inner)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child.set_width(inner.width());

            child.horizontal(|ui| {
                let handle = ui
                    .label(egui::RichText::new("⠿").weak().size(14.0))
                    .interact(Sense::drag());
                if handle.drag_started() && drag_started.is_none() {
                    drag_started = Some(idx);
                }
                if handle.hovered() || handle.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }

                let remaining = ui.available_width();
                let quality_w = 90.0;
                let close_w = 28.0;
                let title_w = (remaining - quality_w - close_w - 8.0).max(60.0);

                {
                    let share = &mut self.live[idx];
                    draw_editable_title(
                        ui,
                        ("live_title", idx),
                        &mut share.title,
                        &share.original_title,
                        title_w,
                    );
                }
                {
                    let share = &mut self.live[idx];
                    let mut q = share.quality_draft;
                    egui::ComboBox::from_id_salt(("live_q", idx))
                        .width(quality_w)
                        .selected_text(q.label())
                        .show_ui(ui, |ui| {
                            for quality in Quality::ALL {
                                ui.selectable_value(&mut q, quality, quality.label());
                            }
                        });
                    share.quality_draft = q;
                }

                if ui.small_button("✖").on_hover_text("Остановить").clicked() {
                    to_stop = Some(idx);
                }
            });

            child.add_space(4.0);

            let preview_h = child.available_height().max(60.0);
            let preview_size = egui::vec2(child.available_width(), preview_h);
            let (preview_rect, _) = child.allocate_exact_size(preview_size, Sense::hover());

            let mut preview_ui = child.new_child(
                egui::UiBuilder::new()
                    .max_rect(preview_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );

            let share = &mut self.live[idx];
            if share.view.has_texture() {
                preview_ui.set_max_size(preview_rect.size());
                share.view.show(&mut preview_ui);
            } else {
                draw_placeholder(
                    &mut preview_ui,
                    preview_rect.size(),
                    &share.title,
                    share.source_kind,
                );
            }

            let handle_color = if resize_resp.hovered() || resize_resp.dragged() {
                ui.visuals().widgets.active.fg_stroke.color
            } else {
                ui.visuals().widgets.noninteractive.fg_stroke.color
            };
            let stroke = Stroke::new(1.5, handle_color);
            let cp = corner_rect.right_bottom();
            ui.painter().line_segment(
                [cp - egui::vec2(10.0, 4.0), cp - egui::vec2(4.0, 10.0)],
                stroke,
            );
            ui.painter().line_segment(
                [cp - egui::vec2(7.0, 2.0), cp - egui::vec2(2.0, 7.0)],
                stroke,
            );

            if is_target && pointer_released {
                drop_target = Some(idx);
            }

            x += tile_w + GRID_GAP;
            col += span;
            row_h = row_h.max(tile_h);
            if col >= max_cols {
                x = row_x;
                y += row_h + GRID_GAP;
                col = 0;
                row_h = 0.0;
            }
        }

        let total_h = (y + row_h - origin.y).max(0.0);
        ui.advance_cursor_after_rect(Rect::from_min_size(origin, egui::vec2(avail, total_h)));

        if let Some(i) = drag_started {
            self.dragging_live_idx = Some(i);
        }
        if let (Some(from), Some(to)) = (self.dragging_live_idx, drop_target) {
            if from != to {
                self.live.swap(from, to);
            }
            self.dragging_live_idx = None;
        }
        if pointer_released {
            self.dragging_live_idx = None;
        }

        if let Some(i) = to_stop {
            let was_media = self.live[i].media_backed;
            self.live.remove(i);
            if was_media && !self.live.iter().any(|s| s.media_backed) {
                media.disconnect_screen();
            }
            if self.live.is_empty() {
                self.phase = Phase::Idle;
            }
        }
    }

    fn handle_action(&mut self, action: DialogAction, media: &mut MediaController) {
        match action {
            DialogAction::ToggleVideo { .. } => {
                // Wayland: единственный source зафиксирован.
                // X11: TODO real preview per source.
            }
            DialogAction::Commit(plan) => {
                // Wayland: preview уже связан со стримом. Переносим VideoView
                // из previews в live. Pipeline продолжает работать.
                if let Some(view) = self.previews.remove(PORTAL_SOURCE_ID) {
                    let vp = plan.videos.first();
                    let quality = vp.map(|v| v.quality).unwrap_or(Quality::Native30);
                    let title = vp
                        .map(|v| {
                            if v.title.is_empty() {
                                v.source_id.clone()
                            } else {
                                v.title.clone()
                            }
                        })
                        .unwrap_or_else(|| "Screen".into());
                    let kind = vp
                        .map(|v| v.source_kind)
                        .unwrap_or(VideoSourceKind::Monitor);
                    let source_id = vp
                        .map(|v| v.source_id.clone())
                        .unwrap_or_else(|| PORTAL_SOURCE_ID.into());

                    self.live.push(LiveShare {
                        original_title: title.clone(),
                        title,
                        source_id,
                        source_kind: kind,
                        view,
                        col_span: 1,
                        height: 220.0,
                        quality_committed: quality,
                        quality_draft: quality,
                        media_backed: true,
                    });
                    tracing::info!("screen_ui: wayland — promoted preview to live");
                } else {
                    // X11: preview не был запущен, стартуем pipeline после Commit.
                    let was_empty = self.live.is_empty();
                    let mut iter = plan.videos.into_iter();

                    if let Some(vp) = iter.next() {
                        self.live.push(LiveShare {
                            title: if vp.title.is_empty() {
                                vp.source_id.clone()
                            } else {
                                vp.title.clone()
                            },
                            original_title: vp.title,
                            source_id: vp.source_id,
                            source_kind: vp.source_kind,
                            view: VideoView::new(),
                            col_span: 1,
                            height: 220.0,
                            quality_committed: vp.quality,
                            quality_draft: vp.quality,
                            media_backed: was_empty,
                        });
                    }
                    for vp in iter {
                        self.live.push(LiveShare {
                            title: if vp.title.is_empty() {
                                vp.source_id.clone()
                            } else {
                                vp.title.clone()
                            },
                            original_title: vp.title,
                            source_id: vp.source_id,
                            source_kind: vp.source_kind,
                            view: VideoView::new(),
                            col_span: 1,
                            height: 220.0,
                            quality_committed: vp.quality,
                            quality_draft: vp.quality,
                            media_backed: false,
                        });
                    }

                    if was_empty && !self.live.is_empty() {
                        tracing::info!("screen_ui: x11 — starting pipeline for first stream");
                        media.request_screen_connect();
                    }
                }

                self.audio = self.audio_draft.clone();
                self.previews.clear();
                self.dialog.reset_after_commit();
                self.phase = Phase::Live;
            }
            DialogAction::Cancel => {
                // Если Wayland и стрим уже запущен порталом — останавливаем.
                if is_wayland_session() && !self.previews.is_empty() {
                    media.disconnect_screen();
                }
                self.audio_draft = self.audio.clone();
                self.previews.clear();
                self.phase = if self.live.is_empty() {
                    Phase::Idle
                } else {
                    Phase::Live
                };
            }
        }
    }
}

impl Default for ScreenUiState {
    fn default() -> Self {
        Self::new()
    }
}
