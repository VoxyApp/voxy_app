use crate::voxy_ui::VoxyTheme;
use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{
    PresenceStatus, VoxyButton, VoxyPillSlider, VoxyTextInput, voxy_avatar_group, voxy_checkbox,
    voxy_kbd, voxy_option_card, voxy_presence_avatar, voxy_radio, voxy_role_pill,
    voxy_segmented_tabs, voxy_status_tag, voxy_switch, voxy_tree_item, voxy_unread_badge,
};
use crate::voxy_ui::theme::Palette;
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GuidelinePage {
    BasicControls,
    AvatarsIdeBadges,
    AddonsPanels,
    MediaTelemetryUploads,
}

impl GuidelinePage {
    pub const ALL: [GuidelinePage; 4] = [
        GuidelinePage::BasicControls,
        GuidelinePage::AvatarsIdeBadges,
        GuidelinePage::AddonsPanels,
        GuidelinePage::MediaTelemetryUploads,
    ];

    pub fn title(self) -> &'static str {
        match self {
            GuidelinePage::BasicControls => "1. Basic & Controls",
            GuidelinePage::AvatarsIdeBadges => "2. Avatars, IDE & Badges",
            GuidelinePage::AddonsPanels => "3. Addons & Panels",
            GuidelinePage::MediaTelemetryUploads => "4. Media, Telemetry & Uploads",
        }
    }

    pub fn banner_heading(self) -> (&'static str, &'static str, &'static str) {
        match self {
            GuidelinePage::BasicControls => (
                "Endless Hub UI Kit • Master Component Guideline",
                "Warm Espresso Theme (#141210) • Unified 8px Radius • Muted Accents (#38A169 / #CF5C5C) • Production Ready",
                "v2.4 • 28 Components",
            ),
            GuidelinePage::AvatarsIdeBadges => (
                "UI Kit • Avatars, Badges, Tooltips & Code Engine",
                "Presence avatars, user role pills, hotkey tooltips and Rust code editor with Git diff markers",
                "IDE & Identity",
            ),
            GuidelinePage::AddonsPanels => (
                "UI Kit • Addons & Desktop Shell Master Guideline",
                "Preferences Layout, Message Action Bars, Reactions, Panel Splitters, Scrollbars & Accordions",
                "Desktop Shell",
            ),
            GuidelinePage::MediaTelemetryUploads => (
                "UI Kit • Media, Uploads & Telemetry Analytics",
                "Image selection grid, dropzone, file transfer items, histograms, sparklines and audio waveforms",
                "Media & DSP",
            ),
        }
    }
}

pub struct UiKitState {
    pub page: GuidelinePage,

    // Page 1: Basic & Controls
    pub check_off: bool,
    pub check_on: bool,
    pub check_soft: bool,
    pub radio_choice: usize,
    pub switch_off: bool,
    pub switch_on: bool,
    pub seg_tab: usize,
    pub search_query: String,
    pub path_query: String,
    pub tag_query: String,
    pub selected_driver: usize,
    pub dropdown_open: bool,
    pub slider_master: f32,
    pub slider_mic: f32,
    pub slider_buffer: f32,
    pub slider_battery: f32,
    pub discrete_idx: usize,
    pub mixer_vols: [f32; 4],
    pub mixer_muted: [bool; 4],
    pub stereo_pan: usize,
    pub cmd_query: String,
    pub snap_to_grid: bool,
    pub active_canvas_tool: usize,
    pub active_editor_tab: usize,
    pub selected_option_card: usize,
    pub tree_src_open: bool,
    pub tree_audio_open: bool,
    pub tree_selected: usize,
    pub selected_day_start: u32,
    pub selected_day_end: u32,

    // Page 2: Avatars, IDE & Badges
    pub active_ide_tab: usize,

    // Page 3: Addons & Panels
    pub settings_section: usize,
    pub pref_device: usize,
    pub pref_input_vol: f32,
    pub pref_noise_suppression: bool,
    pub pref_stereo_hifi: bool,
    pub selected_reaction: usize,
    pub reaction_counts: [u32; 3],
    pub acc_jitter_open: bool,
    pub acc_wgpu_open: bool,
    pub selected_swatch: usize,

    // Page 4: Media, Telemetry & Uploads
    pub selected_media_idx: usize,
    pub voice_playing: bool,
    pub voice_speed_idx: usize,
    pub mini_voice_playing: bool,
}

impl Default for UiKitState {
    fn default() -> Self {
        Self {
            page: GuidelinePage::BasicControls,

            check_off: false,
            check_on: true,
            check_soft: true,
            radio_choice: 1,
            switch_off: false,
            switch_on: true,
            seg_tab: 0,
            search_query: String::new(),
            path_query: "rust-audio-core/".into(),
            tag_query: "buffer latency".into(),
            selected_driver: 0,
            dropdown_open: true,
            slider_master: 75.0,
            slider_mic: 45.0,
            slider_buffer: 60.0,
            slider_battery: 20.0,
            discrete_idx: 2,
            mixer_vols: [85.0, 50.0, 70.0, 25.0],
            mixer_muted: [false, false, true, false],
            stereo_pan: 1,
            cmd_query: "mute".into(),
            snap_to_grid: true,
            active_canvas_tool: 0,
            active_editor_tab: 0,
            selected_option_card: 0,
            tree_src_open: true,
            tree_audio_open: true,
            tree_selected: 0,
            selected_day_start: 14,
            selected_day_end: 17,

            active_ide_tab: 0,

            settings_section: 1,
            pref_device: 0,
            pref_input_vol: 75.0,
            pref_noise_suppression: true,
            pref_stereo_hifi: true,
            selected_reaction: 0,
            reaction_counts: [4, 2, 1],
            acc_jitter_open: true,
            acc_wgpu_open: false,
            selected_swatch: 0,

            selected_media_idx: 0,
            voice_playing: false,
            voice_speed_idx: 1,
            mini_voice_playing: false,
        }
    }
}

fn section_card<R>(
    ui: &mut Ui,
    theme: &VoxyTheme,
    title: &str,
    subtitle: Option<&str>,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    Frame::new()
        .fill(theme.bg_surface)
        .stroke(Stroke::new(1.0, theme.border_subtle))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .strong()
                    .size(14.5)
                    .color(theme.text_highlight),
            );
            if let Some(sub) = subtitle {
                ui.add_space(2.0);
                ui.label(RichText::new(sub).size(11.5).color(theme.text_muted));
            }
            ui.add_space(12.0);
            add_contents(ui)
        })
        .inner
}

impl UiKitState {
    pub fn ui(&mut self, ui: &mut Ui) {
        voxy_common::alloc_scope!("screen::ui_kit");
        let theme = VoxyTheme::current(ui);

        Frame::new()
            .fill(theme.bg_canvas)
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                // Top Page Switcher Bar
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    for p in GuidelinePage::ALL {
                        let active = self.page == p;
                        let btn = if active {
                            VoxyButton::new(p.title()).primary()
                        } else {
                            VoxyButton::new(p.title())
                        };
                        if ui.add(btn).clicked() {
                            self.page = p;
                        }
                    }
                });

                ui.add_space(12.0);

                ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Master Header Banner (matches top header of all 4 Figma boards)
                        let (h_title, h_sub, h_badge) = self.page.banner_heading();
                        Frame::new()
                            .fill(theme.bg_surface)
                            .stroke(Stroke::new(1.0, theme.border_subtle))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(20, 14))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width().max(1180.0));
                                ui.horizontal(|ui| {
                                    // Green square icon badge
                                    let (ic_rect, _) =
                                        ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                                    ui.painter().rect_filled(
                                        ic_rect,
                                        CornerRadius::same(8),
                                        Palette::GREEN_ALPHA_20,
                                    );
                                    ui.painter().rect_stroke(
                                        ic_rect,
                                        CornerRadius::same(8),
                                        Stroke::new(1.0, Palette::GREEN_ALPHA_35),
                                        StrokeKind::Inside,
                                    );
                                    ui.painter()
                                        .circle_filled(ic_rect.center(), 5.0, theme.accent);

                                    ui.add_space(6.0);
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(h_title)
                                                .strong()
                                                .size(17.0)
                                                .color(theme.text_highlight),
                                        );
                                        ui.label(
                                            RichText::new(h_sub).size(12.0).color(theme.text_muted),
                                        );
                                    });

                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        voxy_status_tag(ui, h_badge, theme.accent);
                                    });
                                });
                            });

                        ui.add_space(14.0);

                        match self.page {
                            GuidelinePage::BasicControls => {
                                UiKitState::ui_page_basic(self, ui, &theme)
                            }
                            GuidelinePage::AvatarsIdeBadges => {
                                UiKitState::ui_page_avatars_ide(self, ui, &theme)
                            }
                            GuidelinePage::AddonsPanels => {
                                UiKitState::ui_page_addons_panels(self, ui, &theme)
                            }
                            GuidelinePage::MediaTelemetryUploads => {
                                UiKitState::ui_page_media_telemetry(self, ui, &theme)
                            }
                        }
                    });
            });
    }
}

pub mod addons;
pub mod avatars;
pub mod basic;
pub mod media;

fn draw_guideline_toast(
    ui: &mut Ui,
    theme: &VoxyTheme,
    accent: Color32,
    title: &str,
    subtitle: &str,
) {
    let resp = Frame::new()
        .fill(theme.bg_card)
        .stroke(Stroke::new(1.0, theme.border_subtle))
        .corner_radius(theme.radius)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(title)
                            .strong()
                            .size(12.5)
                            .color(theme.text_highlight),
                    );
                    ui.label(RichText::new(subtitle).size(11.0).color(theme.text_muted));
                });
            });
        })
        .response;

    let bar = Rect::from_min_size(
        Pos2::new(resp.rect.left() + 3.0, resp.rect.top() + 4.0),
        Vec2::new(3.0, (resp.rect.height() - 8.0).max(4.0)),
    );
    ui.painter().rect_filled(bar, CornerRadius::same(2), accent);
}

fn draw_cursor_tag(painter: &egui::Painter, pos: Pos2, text: &str, color: Color32) {
    painter.circle_filled(pos, 4.0, color);
    let galley =
        painter.layout_no_wrap(text.to_string(), FontId::proportional(10.5), Color32::WHITE);
    let pill = Rect::from_min_size(
        pos + Vec2::new(6.0, 4.0),
        galley.size() + Vec2::new(10.0, 4.0),
    );
    painter.rect_filled(pill, CornerRadius::same(4), color);
    painter.galley(pill.min + Vec2::new(5.0, 2.0), galley, Color32::WHITE);
}

fn draw_setting_toggle_row(
    ui: &mut Ui,
    theme: &VoxyTheme,
    title: &str,
    subtitle: &str,
    val: &mut bool,
) {
    Frame::new()
        .fill(theme.bg_element)
        .corner_radius(theme.radius)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            let total_w = ui.available_width();
            let text_w = (total_w - 50.0).max(120.0);
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(text_w, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(text_w);
                        ui.label(
                            RichText::new(title)
                                .strong()
                                .size(12.5)
                                .color(theme.text_highlight),
                        );
                        ui.label(RichText::new(subtitle).size(11.0).color(theme.text_muted));
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    voxy_switch(ui, val);
                });
            });
        });
}

fn draw_splitter_preview(ui: &mut Ui, theme: &VoxyTheme, active: bool, label: &str) {
    ui.vertical(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(12.0, 68.0), Sense::hover());
        let p = ui.painter();
        let line_col = if active {
            theme.accent
        } else {
            theme.border_default
        };
        p.line_segment(
            [
                Pos2::new(r.center().x, r.top()),
                Pos2::new(r.center().x, r.bottom()),
            ],
            Stroke::new(2.0, line_col),
        );
        p.rect_filled(
            Rect::from_center_size(r.center(), Vec2::new(6.0, 22.0)),
            CornerRadius::same(3),
            line_col,
        );
        ui.add_space(4.0);
        ui.label(RichText::new(label).size(11.0).color(theme.text_muted));
    });
}

fn draw_scrollbar_preview(
    ui: &mut Ui,
    theme: &VoxyTheme,
    width: f32,
    header: &str,
    thumb_col: Color32,
) {
    ui.vertical(|ui| {
        ui.label(
            RichText::new(header)
                .size(9.5)
                .strong()
                .color(theme.text_muted),
        );
        ui.add_space(6.0);
        let (r, _) = ui.allocate_exact_size(Vec2::new(width, 72.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(r, CornerRadius::same((width * 0.5) as u8), theme.bg_element);
        p.rect_filled(
            Rect::from_min_size(Pos2::new(r.left(), r.top() + 12.0), Vec2::new(width, 32.0)),
            CornerRadius::same((width * 0.5) as u8),
            thumb_col,
        );
    });
}

fn draw_upload_row(
    ui: &mut Ui,
    theme: &VoxyTheme,
    ext: &str,
    name: &str,
    meta: &str,
    progress: Option<f32>,
    accent: Color32,
    badge: &str,
) {
    Frame::new()
        .fill(theme.bg_card)
        .stroke(Stroke::new(1.0, theme.border_subtle))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                voxy_status_tag(ui, ext, accent);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(name)
                            .strong()
                            .size(12.5)
                            .color(theme.text_highlight),
                    );
                    ui.label(RichText::new(meta).size(11.0).color(theme.text_muted));
                    if let Some(prog) = progress {
                        ui.add_space(4.0);
                        let (bar, _) =
                            ui.allocate_exact_size(Vec2::new(160.0, 4.0), Sense::hover());
                        ui.painter()
                            .rect_filled(bar, CornerRadius::same(2), theme.bg_element);
                        ui.painter().rect_filled(
                            Rect::from_min_size(bar.min, Vec2::new(bar.width() * prog, 4.0)),
                            CornerRadius::same(2),
                            accent,
                        );
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    voxy_status_tag(ui, badge, accent);
                });
            });
        });
}

fn draw_radial_gauge(
    ui: &mut Ui,
    theme: &VoxyTheme,
    fraction: f32,
    center_text: &str,
    label: &str,
    color: Color32,
) {
    draw_radial_gauge_with_sub(ui, theme, fraction, center_text, label, "", color);
}

fn draw_radial_gauge_with_sub(
    ui: &mut Ui,
    theme: &VoxyTheme,
    fraction: f32,
    center_text: &str,
    label: &str,
    sub: &str,
    color: Color32,
) {
    ui.vertical(|ui| {
        let size = 66.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        let p = ui.painter();
        let c = rect.center();
        let r = size * 0.5 - 5.0;
        p.circle_stroke(c, r, Stroke::new(5.0, theme.bg_element));

        let steps = 32;
        let max_angle = std::f32::consts::TAU * fraction.clamp(0.0, 1.0);
        let start_angle = -std::f32::consts::FRAC_PI_2;
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = start_angle + max_angle * (i as f32 / steps as f32);
                Pos2::new(c.x + r * a.cos(), c.y + r * a.sin())
            })
            .collect();
        if pts.len() >= 2 {
            p.add(egui::Shape::line(pts, Stroke::new(5.0, color)));
        }

        p.text(
            c,
            Align2::CENTER_CENTER,
            center_text,
            FontId::proportional(13.5),
            theme.text_highlight,
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(label)
                .strong()
                .size(11.5)
                .color(theme.text_primary),
        );
        if !sub.is_empty() {
            ui.label(RichText::new(sub).size(10.0).color(theme.text_muted));
        }
    });
}

fn draw_stat_tile(
    ui: &mut Ui,
    theme: &VoxyTheme,
    width: f32,
    header: &str,
    big_value: &str,
    footer: &str,
    accent: Color32,
) {
    Frame::new()
        .fill(theme.bg_card)
        .stroke(Stroke::new(1.0, theme.border_subtle))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width((width - 22.0).max(90.0));
            ui.label(
                RichText::new(header)
                    .size(9.5)
                    .strong()
                    .color(theme.text_muted),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(big_value)
                    .strong()
                    .size(18.0)
                    .color(theme.text_highlight),
            );
            ui.add_space(2.0);
            ui.label(RichText::new(format!("{footer}")).size(10.5).color(accent));
        });
}
