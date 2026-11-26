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
                            GuidelinePage::BasicControls => self.ui_page_basic(ui, &theme),
                            GuidelinePage::AvatarsIdeBadges => self.ui_page_avatars_ide(ui, &theme),
                            GuidelinePage::AddonsPanels => self.ui_page_addons_panels(ui, &theme),
                            GuidelinePage::MediaTelemetryUploads => {
                                self.ui_page_media_telemetry(ui, &theme)
                            }
                        }
                    });
            });
    }

    // =========================================================================
    // PAGE 1: BASIC & CONTROLS (4-column master layout from basic.png)
    // =========================================================================
    fn ui_page_basic(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        let total_w = ui.available_width().max(1360.0);
        let gap = 16.0;
        let col_w = (total_w - gap * 3.0) / 4.0;

        ui.allocate_ui_with_layout(
            Vec2::new(total_w, 1180.0),
            Layout::left_to_right(Align::TOP),
            |ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // --- COLUMN 1: Buttons, Toggles, Inputs, Dropdowns ---
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 1180.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        // 1. Buttons
                        section_card(
                            ui,
                            theme,
                            "Buttons (Primary, Secondary, Danger, Ghost)",
                            Some("8px radius • States: Default, Hover, Active, Disabled"),
                            |ui| {
                                let bw = (ui.available_width() - 18.0) / 4.0;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let _ = ui.add(
                                        VoxyButton::new("Confirm")
                                            .primary()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Hover")
                                            .primary()
                                            .force_hover()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Active")
                                            .primary()
                                            .force_active()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Disabled")
                                            .primary()
                                            .enabled(false)
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                });
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let _ = ui.add(
                                        VoxyButton::new("Surface").min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Hover")
                                            .force_hover()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Focus")
                                            .force_focus()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Locked")
                                            .enabled(false)
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                });
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let _ = ui.add(
                                        VoxyButton::new("Delete")
                                            .danger()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Hover")
                                            .danger()
                                            .force_hover()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Quiet")
                                            .danger_subtle()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Disabled")
                                            .danger()
                                            .enabled(false)
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                });
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    let _ = ui.add(VoxyButton::new("Ghost").ghost());
                                    let _ = ui.add(VoxyButton::new("Hover").ghost().force_hover());
                                    let _ = ui.add(VoxyButton::new("X").icon());
                                    let _ = ui.add(VoxyButton::new("OK").primary().icon());
                                    voxy_status_tag(ui, "CONNECTED", theme.status_online);
                                });
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("DEFAULT").size(9.5).color(theme.text_muted),
                                    );
                                    ui.add_space(28.0);
                                    ui.label(
                                        RichText::new("HOVER").size(9.5).color(theme.text_muted),
                                    );
                                    ui.add_space(26.0);
                                    ui.label(
                                        RichText::new("ACTIVE / FOCUS")
                                            .size(9.5)
                                            .color(theme.text_muted),
                                    );
                                    ui.add_space(16.0);
                                    ui.label(
                                        RichText::new("DISABLED").size(9.5).color(theme.text_muted),
                                    );
                                });
                            },
                        );

                        // 2. Selection Controls & Switches
                        section_card(
                            ui,
                            theme,
                            "Selection Controls & Switches",
                            Some("Checkboxes, radio buttons, micro-switches"),
                            |ui| {
                                ui.horizontal(|ui| {
                                    voxy_checkbox(ui, &mut self.check_off, "Off");
                                    ui.add_space(12.0);
                                    voxy_checkbox(ui, &mut self.check_on, "Active");
                                    ui.add_space(12.0);
                                    voxy_checkbox(ui, &mut self.check_soft, "Soft");
                                    ui.add_space(12.0);
                                    ui.add_enabled_ui(false, |ui| {
                                        let mut locked = true;
                                        voxy_checkbox(ui, &mut locked, "Locked");
                                    });
                                });
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    if voxy_radio(ui, self.radio_choice == 0, "Radio Off").clicked()
                                    {
                                        self.radio_choice = 0;
                                    }
                                    ui.add_space(14.0);
                                    if voxy_radio(ui, self.radio_choice == 1, "Radio Active")
                                        .clicked()
                                    {
                                        self.radio_choice = 1;
                                    }
                                    ui.add_space(14.0);
                                    ui.add_enabled_ui(false, |ui| {
                                        voxy_radio(ui, false, "Disabled");
                                    });
                                });
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    voxy_switch(ui, &mut self.switch_off);
                                    ui.label("Off");
                                    ui.add_space(16.0);
                                    voxy_switch(ui, &mut self.switch_on);
                                    ui.label("Enabled");
                                    ui.add_space(16.0);
                                    ui.add_enabled_ui(false, |ui| {
                                        let mut dis = false;
                                        voxy_switch(ui, &mut dis);
                                        ui.label("Locked");
                                    });
                                });
                                ui.add_space(12.0);
                                voxy_segmented_tabs(
                                    ui,
                                    &mut self.seg_tab,
                                    &[
                                        (0, "Chat", None),
                                        (1, "Canvas", None),
                                        (2, "Code View", None),
                                    ],
                                );
                            },
                        );

                        // 3. Inputs & Text Fields
                        section_card(
                            ui,
                            theme,
                            "Inputs & Text Fields",
                            Some("Prefixes, tags, focus rings and locked states"),
                            |ui| {
                                VoxyTextInput::new(&mut self.search_query)
                                    .search()
                                    .placeholder("Search channels, rooms, docs...")
                                    .show(ui);
                                ui.add_space(8.0);
                                VoxyTextInput::new(&mut self.path_query)
                                    .placeholder("rust-audio-core/")
                                    .show(ui);
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    voxy_status_tag(ui, "#audio", theme.accent);
                                    VoxyTextInput::new(&mut self.tag_query)
                                        .placeholder("buffer latency")
                                        .show(ui);
                                });
                                ui.add_space(8.0);
                                ui.add_enabled_ui(false, |ui| {
                                    let mut locked_tok = "Hardware-locked room token".to_string();
                                    VoxyTextInput::new(&mut locked_tok).show(ui);
                                });
                            },
                        );

                        // 4. Selects & Combobox Popover
                        section_card(
                            ui,
                            theme,
                            "Selects & Combobox Popover",
                            Some("Closed state, hover and opened menu"),
                            |ui| {
                                ui.label(
                                    RichText::new("AUDIO DRIVER")
                                        .size(10.0)
                                        .strong()
                                        .color(theme.text_muted),
                                );
                                ui.add_space(4.0);
                                let drivers = [
                                    "CoreAudio (MacBook Pro)",
                                    "BlackHole 16ch Loopback",
                                    "Universal Audio Apollo (USB)",
                                ];
                                egui::ComboBox::from_id_salt("guideline_driver_select")
                                    .width(ui.available_width())
                                    .selected_text(drivers[self.selected_driver])
                                    .show_ui(ui, |ui| {
                                        for (i, d) in drivers.iter().enumerate() {
                                            ui.selectable_value(&mut self.selected_driver, i, *d);
                                        }
                                    });

                                ui.add_space(10.0);
                                // Static opened popover preview matching screenshot
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_default))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(6))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let opts = [
                                            ("CoreAudio (Default 2ch)", "✓", true),
                                            ("BlackHole 16ch Loopback", "Virtual", false),
                                            ("Universal Audio Apollo (USB)", "8ch", false),
                                        ];
                                        for (idx, (name, meta, active)) in opts.iter().enumerate() {
                                            let row_bg = if *active {
                                                Palette::GREEN_ALPHA_15
                                            } else if idx == 2 {
                                                theme.bg_element
                                            } else {
                                                Color32::TRANSPARENT
                                            };
                                            Frame::new()
                                                .fill(row_bg)
                                                .corner_radius(CornerRadius::same(6))
                                                .inner_margin(Margin::symmetric(8, 6))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(*name).size(12.5).color(
                                                                if *active {
                                                                    theme.text_highlight
                                                                } else {
                                                                    theme.text_primary
                                                                },
                                                            ),
                                                        );
                                                        ui.with_layout(
                                                            Layout::right_to_left(Align::Center),
                                                            |ui| {
                                                                ui.label(
                                                                    RichText::new(*meta)
                                                                        .size(11.0)
                                                                        .color(if *active {
                                                                            theme.accent
                                                                        } else {
                                                                            theme.text_muted
                                                                        }),
                                                                );
                                                            },
                                                        );
                                                    });
                                                });
                                        }
                                    });
                            },
                        );
                    },
                );

                // --- COLUMN 2: Pill Sliders, Audio Mixer, Stepper, Radial Telemetry ---
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 1180.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        // 1. Unified 8px Pill Sliders
                        section_card(
                            ui,
                            theme,
                            "Unified 8px Pill Sliders",
                            Some("Height: 34px • Radius: 8px • Subtle non-distracting indicators"),
                            |ui| {
                                ui.add(VoxyPillSlider::new(
                                    &mut self.slider_master,
                                    0.0..=100.0,
                                    "Master Output",
                                ));
                                ui.add_space(6.0);
                                ui.add(
                                    VoxyPillSlider::new(
                                        &mut self.slider_mic,
                                        0.0..=100.0,
                                        "Input Mic Gain",
                                    )
                                    .fill_color(theme.accent_muted),
                                );
                                ui.add_space(6.0);
                                ui.add(VoxyPillSlider::new(
                                    &mut self.slider_buffer,
                                    0.0..=100.0,
                                    "Buffer Frame Latency",
                                ));
                                ui.add_space(6.0);
                                ui.add(
                                    VoxyPillSlider::new(
                                        &mut self.slider_battery,
                                        0.0..=100.0,
                                        "Battery Level",
                                    )
                                    .fill_color(theme.warning),
                                );
                                ui.add_space(6.0);
                                let mut bitrate = 256.0;
                                ui.add(
                                    VoxyPillSlider::new(
                                        &mut bitrate,
                                        0.0..=256.0,
                                        "Opus Bitrate (Max)",
                                    )
                                    .suffix(" kbps"),
                                );
                                ui.add_space(6.0);
                                let mut locked_val = 30.0;
                                ui.add(
                                    VoxyPillSlider::new(
                                        &mut locked_val,
                                        0.0..=100.0,
                                        "Hardware Echo Filter",
                                    )
                                    .enabled(false),
                                );
                            },
                        );

                        // 2. Per-User Multi-Source Audio Mixer
                        section_card(
                            ui,
                            theme,
                            "Per-User Multi-Source Audio Mixer",
                            Some("Compact 340px popover with retained mute volume"),
                            |ui| {
                                ui.horizontal(|ui| {
                                    voxy_presence_avatar(ui, "AS", 28.0, PresenceStatus::Online);
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("artem_dev")
                                                    .strong()
                                                    .size(13.0)
                                                    .color(theme.text_highlight),
                                            );
                                            voxy_role_pill(ui, "HOST", Palette::AMBER_500);
                                        });
                                        ui.label(
                                            RichText::new("3 streams online • 12ms")
                                                .size(11.0)
                                                .color(theme.text_muted),
                                        );
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.add(VoxyButton::new("Mute All").small()).clicked() {
                                            let all_m = self.mixer_muted.iter().all(|&m| m);
                                            for m in &mut self.mixer_muted {
                                                *m = !all_m;
                                            }
                                        }
                                    });
                                });
                                ui.separator();

                                let tracks =
                                    ["Voice (Mic)", "Screen / App", "Music / DAW", "Soundboard"];
                                for (i, name) in tracks.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        let w = (ui.available_width() - 34.0).max(100.0);
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(w, 34.0),
                                            Layout::top_down(Align::Min),
                                            |ui| {
                                                ui.add(
                                                    VoxyPillSlider::new(
                                                        &mut self.mixer_vols[i],
                                                        0.0..=100.0,
                                                        *name,
                                                    )
                                                    .enabled(!self.mixer_muted[i]),
                                                );
                                            },
                                        );
                                        let icon = if self.mixer_muted[i] { "X" } else { "M" };
                                        let btn = if self.mixer_muted[i] {
                                            VoxyButton::new(icon).danger().small()
                                        } else {
                                            VoxyButton::new(icon).small()
                                        };
                                        if ui.add(btn).clicked() {
                                            self.mixer_muted[i] = !self.mixer_muted[i];
                                        }
                                    });
                                    ui.add_space(4.0);
                                }

                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("STEREO PAN")
                                            .size(10.5)
                                            .strong()
                                            .color(theme.text_muted),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        voxy_segmented_tabs(
                                            ui,
                                            &mut self.stereo_pan,
                                            &[(0, "L", None), (1, "CENTER", None), (2, "R", None)],
                                        );
                                    });
                                });
                            },
                        );

                        // 3. Stepped Pipeline Progression
                        section_card(
                            ui,
                            theme,
                            "Stepped Pipeline Progression",
                            Some("Готов • Готовится • Выдается"),
                            |ui| {
                                ui.horizontal(|ui| {
                                    voxy_status_tag(ui, "✓ Готов (Verified)", theme.status_online);
                                    voxy_status_tag(ui, "⏳ Готовится", theme.accent);
                                    voxy_status_tag(ui, "3 Выдается", theme.text_muted);
                                });
                            },
                        );

                        // 4. Loaders & Radial Telemetry
                        section_card(ui, theme, "Loaders & Radial Telemetry", None, |ui| {
                            ui.horizontal(|ui| {
                                draw_radial_gauge(
                                    ui,
                                    theme,
                                    0.74,
                                    "74%",
                                    "DSP CPU",
                                    theme.status_online,
                                );
                                ui.add_space(24.0);
                                draw_radial_gauge(ui, theme, 0.38, "38%", "RAM Cache", theme.info);
                                ui.add_space(24.0);
                                draw_radial_gauge(
                                    ui,
                                    theme,
                                    0.22,
                                    "1.2ms",
                                    "Jitter",
                                    theme.warning,
                                );
                            });
                        });
                    },
                );

                // --- COLUMN 3: Toasts, Command Palette, Canvas Toolbar, Tabs, Context Menu ---
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 1180.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        // 1. Toasts & Popover Notifications
                        section_card(
                            ui,
                            theme,
                            "Toasts & Popover Notifications",
                            Some("Success, Warning, Critical and Info"),
                            |ui| {
                                draw_guideline_toast(
                                    ui,
                                    theme,
                                    theme.status_online,
                                    "Audio Stream Synced",
                                    "CoreAudio buffer initialized at 256 smp.",
                                );
                                ui.add_space(6.0);
                                draw_guideline_toast(
                                    ui,
                                    theme,
                                    theme.warning,
                                    "Buffer Spike",
                                    "Latency spike detected: 142 ms RTT.",
                                );
                                ui.add_space(6.0);
                                draw_guideline_toast(
                                    ui,
                                    theme,
                                    theme.danger,
                                    "Connection Terminated",
                                    "QUIC handshake timed out.",
                                );
                                ui.add_space(8.0);
                                ui.horizontal_wrapped(|ui| {
                                    voxy_kbd(ui, "Mute mic ⌘M");
                                    voxy_role_pill(ui, "OWNER", Palette::AMBER_500);
                                    voxy_role_pill(ui, "ADMIN", Palette::RED_500);
                                    voxy_role_pill(ui, "MOD", Palette::BLUE_500);
                                    voxy_role_pill(ui, "GUEST", Palette::GRAY_500);
                                });
                            },
                        );

                        // 2. Command Palette (⌘K)
                        section_card(ui, theme, "Command Palette (⌘K)", None, |ui| {
                            Frame::new()
                                .fill(theme.bg_card)
                                .stroke(Stroke::new(1.0, theme.border_default))
                                .corner_radius(theme.radius)
                                .inner_margin(Margin::same(8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    VoxyTextInput::new(&mut self.cmd_query)
                                        .search()
                                        .placeholder("Type a command...")
                                        .show(ui);
                                    ui.add_space(6.0);
                                    let cmds = [
                                        ("Mute Microphone (Toggle)", "⇧⌘M", true),
                                        ("Mute All Participants", "⌥A", false),
                                        ("Jump to #general-voice", "Room", false),
                                        ("Audio Telemetry Dashboard", "⌘,", false),
                                    ];
                                    for (title, key, selected) in cmds {
                                        Frame::new()
                                            .fill(if selected {
                                                Palette::GREEN_ALPHA_15
                                            } else {
                                                Color32::TRANSPARENT
                                            })
                                            .corner_radius(CornerRadius::same(6))
                                            .inner_margin(Margin::symmetric(8, 5))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new(title).size(12.5).color(
                                                            if selected {
                                                                theme.text_highlight
                                                            } else {
                                                                theme.text_primary
                                                            },
                                                        ),
                                                    );
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            voxy_kbd(ui, key);
                                                        },
                                                    );
                                                });
                                            });
                                    }
                                });
                        });

                        // 3. Canvas Floating Toolbar & Cursors
                        section_card(ui, theme, "Canvas Floating Toolbar & Cursors", None, |ui| {
                            Frame::new()
                                .fill(theme.bg_card)
                                .stroke(Stroke::new(1.0, theme.border_subtle))
                                .corner_radius(theme.radius)
                                .inner_margin(Margin::same(6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        for (idx, ic) in
                                            ["Ptr", "Pan", "Box", "Arc", "T"].iter().enumerate()
                                        {
                                            let b = if self.active_canvas_tool == idx {
                                                VoxyButton::new(*ic).primary().small()
                                            } else {
                                                VoxyButton::new(*ic).ghost().small()
                                            };
                                            if ui.add(b).clicked() {
                                                self.active_canvas_tool = idx;
                                            }
                                        }
                                        ui.separator();
                                        ui.label(RichText::new("100%").size(12.0));
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                let snap_btn = if self.snap_to_grid {
                                                    VoxyButton::new("SNAP TO GRID")
                                                        .primary()
                                                        .small()
                                                } else {
                                                    VoxyButton::new("SNAP TO GRID").small()
                                                };
                                                if ui.add(snap_btn).clicked() {
                                                    self.snap_to_grid = !self.snap_to_grid;
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(8.0);
                            // Dotted canvas preview with live multiplayer cursors
                            let (c_rect, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 120.0),
                                Sense::hover(),
                            );
                            let p = ui.painter();
                            p.rect_filled(c_rect, theme.radius, theme.bg_canvas);
                            p.rect_stroke(
                                c_rect,
                                theme.radius,
                                Stroke::new(1.0, theme.border_subtle),
                                StrokeKind::Inside,
                            );
                            // Grid dots
                            let mut gx = c_rect.left() + 20.0;
                            while gx < c_rect.right() - 10.0 {
                                let mut gy = c_rect.top() + 20.0;
                                while gy < c_rect.bottom() - 10.0 {
                                    p.circle_filled(Pos2::new(gx, gy), 1.2, theme.border_default);
                                    gy += 28.0;
                                }
                                gx += 36.0;
                            }
                            draw_cursor_tag(
                                p,
                                c_rect.min + Vec2::new(32.0, 22.0),
                                "artem_dev",
                                theme.accent,
                            );
                            draw_cursor_tag(
                                p,
                                c_rect.min + Vec2::new(150.0, 62.0),
                                "ilya_core • Moving audio node...",
                                theme.info,
                            );
                        });

                        // 4. Editor Tabs
                        section_card(ui, theme, "Editor Tabs", None, |ui| {
                            voxy_segmented_tabs(
                                ui,
                                &mut self.active_editor_tab,
                                &[
                                    (0, "mixer.rs", None),
                                    (1, "pipeline.rs", None),
                                    (2, "Board Canvas", None),
                                ],
                            );
                        });

                        // 5. Desktop Context Menu
                        section_card(ui, theme, "Desktop Context Menu", None, |ui| {
                            Frame::new()
                                .fill(theme.bg_card)
                                .stroke(Stroke::new(1.0, theme.border_default))
                                .corner_radius(theme.radius)
                                .inner_margin(Margin::same(6))
                                .show(ui, |ui| {
                                    ui.set_width(230.0);
                                    let items = [
                                        ("Reply in Thread", "⌘R", false, false),
                                        ("Copy Code Reference", "⌘C", true, false),
                                        ("Pin to Voice Channel", "⌘P", false, false),
                                        ("Focus on Live Canvas", ">", false, false),
                                        ("Delete Stream Item", "⌫", false, true),
                                    ];
                                    for (lbl, key, hovered, danger) in items {
                                        Frame::new()
                                            .fill(if hovered {
                                                theme.bg_element
                                            } else {
                                                Color32::TRANSPARENT
                                            })
                                            .corner_radius(CornerRadius::same(5))
                                            .inner_margin(Margin::symmetric(8, 4))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(RichText::new(lbl).size(12.0).color(
                                                        if danger {
                                                            theme.danger
                                                        } else {
                                                            theme.text_primary
                                                        },
                                                    ));
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            ui.label(
                                                                RichText::new(key)
                                                                    .size(11.0)
                                                                    .color(theme.text_muted),
                                                            );
                                                        },
                                                    );
                                                });
                                            });
                                    }
                                });
                        });
                    },
                );

                // --- COLUMN 4: Option Cards, File Tree, Data Table, DatePicker ---
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 1180.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        // 1. Selectable Option Cards
                        section_card(ui, theme, "Selectable Option Cards", None, |ui| {
                            ui.horizontal(|ui| {
                                if voxy_option_card(
                                    ui,
                                    self.selected_option_card == 0,
                                    "Ultra Lossless",
                                    "256 kbps • Stereo",
                                    "Opus raw audio fidelity.",
                                )
                                .clicked()
                                {
                                    self.selected_option_card = 0;
                                }
                                if voxy_option_card(
                                    ui,
                                    self.selected_option_card == 1,
                                    "Balanced Voice",
                                    "96 kbps • Mono",
                                    "Bandwidth saving mode.",
                                )
                                .clicked()
                                {
                                    self.selected_option_card = 1;
                                }
                            });
                        });

                        // 2. File Tree Hierarchy (Explorer)
                        section_card(ui, theme, "File Tree Hierarchy (Explorer)", None, |ui| {
                            Frame::new()
                                .fill(theme.bg_card)
                                .stroke(Stroke::new(1.0, theme.border_subtle))
                                .corner_radius(theme.radius)
                                .inner_margin(Margin::same(6))
                                .show(ui, |ui| {
                                    if voxy_tree_item(
                                        ui,
                                        0,
                                        Some(self.tree_src_open),
                                        VoxyIcon::Folder,
                                        "src/",
                                        false,
                                        None,
                                    )
                                    .clicked()
                                    {
                                        self.tree_src_open = !self.tree_src_open;
                                    }
                                    if self.tree_src_open {
                                        if voxy_tree_item(
                                            ui,
                                            1,
                                            Some(self.tree_audio_open),
                                            VoxyIcon::Folder,
                                            "audio/",
                                            false,
                                            None,
                                        )
                                        .clicked()
                                        {
                                            self.tree_audio_open = !self.tree_audio_open;
                                        }
                                        if self.tree_audio_open {
                                            if voxy_tree_item(
                                                ui,
                                                2,
                                                None,
                                                VoxyIcon::File,
                                                "mixer.rs  (34 KB)",
                                                self.tree_selected == 0,
                                                None,
                                            )
                                            .clicked()
                                            {
                                                self.tree_selected = 0;
                                            }
                                            if voxy_tree_item(
                                                ui,
                                                2,
                                                None,
                                                VoxyIcon::File,
                                                "pipeline.rs  [M]",
                                                self.tree_selected == 1,
                                                None,
                                            )
                                            .clicked()
                                            {
                                                self.tree_selected = 1;
                                            }
                                        }
                                        let _ = voxy_tree_item(
                                            ui,
                                            1,
                                            Some(false),
                                            VoxyIcon::Folder,
                                            "net/  (4 items)",
                                            false,
                                            None,
                                        );
                                    }
                                    if voxy_tree_item(
                                        ui,
                                        0,
                                        None,
                                        VoxyIcon::File,
                                        "Cargo.toml  [U]",
                                        self.tree_selected == 2,
                                        None,
                                    )
                                    .clicked()
                                    {
                                        self.tree_selected = 2;
                                    }
                                    if voxy_tree_item(
                                        ui,
                                        0,
                                        None,
                                        VoxyIcon::File,
                                        "README.md",
                                        self.tree_selected == 3,
                                        None,
                                    )
                                    .clicked()
                                    {
                                        self.tree_selected = 3;
                                    }
                                });
                        });

                        // 3. Telemetry Data Table
                        section_card(ui, theme, "Telemetry Data Table", None, |ui| {
                            Frame::new()
                                .fill(theme.bg_card)
                                .stroke(Stroke::new(1.0, theme.border_subtle))
                                .corner_radius(theme.radius)
                                .inner_margin(Margin::same(8))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.add_sized(
                                            [150.0, 16.0],
                                            egui::Label::new(
                                                RichText::new("PEER")
                                                    .size(10.5)
                                                    .strong()
                                                    .color(theme.text_muted),
                                            ),
                                        );
                                        ui.add_sized(
                                            [60.0, 16.0],
                                            egui::Label::new(
                                                RichText::new("RTT")
                                                    .size(10.5)
                                                    .strong()
                                                    .color(theme.text_muted),
                                            ),
                                        );
                                        ui.add_sized(
                                            [60.0, 16.0],
                                            egui::Label::new(
                                                RichText::new("RATE")
                                                    .size(10.5)
                                                    .strong()
                                                    .color(theme.text_muted),
                                            ),
                                        );
                                        ui.label(
                                            RichText::new("STATUS")
                                                .size(10.5)
                                                .strong()
                                                .color(theme.text_muted),
                                        );
                                    });
                                    ui.separator();
                                    let peers = [
                                        (
                                            "client_01 (Host)",
                                            "2 ms",
                                            "256 k",
                                            "LIVE",
                                            theme.status_online,
                                        ),
                                        (
                                            "peer_remote_94",
                                            "12 ms",
                                            "192 k",
                                            "LIVE",
                                            theme.status_online,
                                        ),
                                        ("mobile_5g_guest", "84 ms", "64 k", "WARN", theme.warning),
                                        ("bot_recorder", "—", "0 k", "DOWN", theme.danger),
                                    ];
                                    for (peer, rtt, rate, st, col) in peers {
                                        ui.horizontal(|ui| {
                                            ui.add_sized(
                                                [150.0, 22.0],
                                                egui::Label::new(RichText::new(peer).size(12.0)),
                                            );
                                            ui.add_sized(
                                                [60.0, 22.0],
                                                egui::Label::new(
                                                    RichText::new(rtt).monospace().size(12.0),
                                                ),
                                            );
                                            ui.add_sized(
                                                [60.0, 22.0],
                                                egui::Label::new(
                                                    RichText::new(rate).monospace().size(12.0),
                                                ),
                                            );
                                            voxy_status_tag(ui, st, col);
                                        });
                                        ui.add_space(3.0);
                                    }
                                    ui.separator();
                                    ui.label(
                                        RichText::new("Showing 4 of 4 active peers")
                                            .size(11.0)
                                            .color(theme.text_muted),
                                    );
                                });
                        });

                        // 4. DatePicker (Range & Event Markers)
                        section_card(
                            ui,
                            theme,
                            "DatePicker (Range & Event Markers)",
                            None,
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("October 2026")
                                            .strong()
                                            .size(13.5)
                                            .color(theme.text_highlight),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let _ = ui.add(VoxyButton::new(">").small());
                                        let _ = ui.add(VoxyButton::new("<").small());
                                    });
                                });
                                ui.add_space(6.0);
                                let days_hdr = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
                                let cell_w = (ui.available_width() / 7.0).floor();
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    for d in days_hdr {
                                        ui.add_sized(
                                            [cell_w, 18.0],
                                            egui::Label::new(
                                                RichText::new(d).size(10.0).color(theme.text_muted),
                                            ),
                                        );
                                    }
                                });

                                let weeks: [[(u32, bool); 7]; 4] = [
                                    [
                                        (28, false),
                                        (29, false),
                                        (30, false),
                                        (1, true),
                                        (2, true),
                                        (3, true),
                                        (4, true),
                                    ],
                                    [
                                        (5, true),
                                        (6, true),
                                        (7, true),
                                        (8, true),
                                        (9, true),
                                        (10, true),
                                        (11, true),
                                    ],
                                    [
                                        (12, true),
                                        (13, true),
                                        (14, true),
                                        (15, true),
                                        (16, true),
                                        (17, true),
                                        (18, true),
                                    ],
                                    [
                                        (19, true),
                                        (20, true),
                                        (21, true),
                                        (22, true),
                                        (23, true),
                                        (24, true),
                                        (25, true),
                                    ],
                                ];

                                for week in weeks {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 0.0;
                                        for (day, in_month) in week {
                                            let in_range = in_month
                                                && day >= self.selected_day_start
                                                && day <= self.selected_day_end;
                                            let is_edge = in_month
                                                && (day == self.selected_day_start
                                                    || day == self.selected_day_end);
                                            let (rect, resp) = ui.allocate_exact_size(
                                                Vec2::new(cell_w, 26.0),
                                                Sense::click(),
                                            );
                                            if resp.clicked() && in_month {
                                                self.selected_day_start = day;
                                                self.selected_day_end = (day + 3).min(25);
                                            }
                                            let p = ui.painter();
                                            if is_edge {
                                                p.rect_filled(
                                                    rect.shrink(2.0),
                                                    CornerRadius::same(6),
                                                    theme.accent,
                                                );
                                            } else if in_range {
                                                p.rect_filled(
                                                    rect.shrink2(Vec2::new(0.0, 2.0)),
                                                    CornerRadius::ZERO,
                                                    Palette::GREEN_ALPHA_20,
                                                );
                                            } else if in_month && day == 7 {
                                                p.rect_stroke(
                                                    rect.shrink(2.0),
                                                    CornerRadius::same(6),
                                                    Stroke::new(1.0, theme.border_default),
                                                    StrokeKind::Inside,
                                                );
                                            }
                                            let col = if is_edge {
                                                theme.text_highlight
                                            } else if in_month {
                                                theme.text_primary
                                            } else {
                                                theme.text_subtle
                                            };
                                            p.text(
                                                rect.center(),
                                                Align2::CENTER_CENTER,
                                                day.to_string(),
                                                FontId::proportional(12.0),
                                                col,
                                            );
                                        }
                                    });
                                }
                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "Oct {} – {} ({} days selected)",
                                            self.selected_day_start,
                                            self.selected_day_end,
                                            self.selected_day_end - self.selected_day_start + 1
                                        ))
                                        .size(11.5)
                                        .color(theme.text_muted),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let _ = ui.add(VoxyButton::new("Apply").primary().small());
                                    });
                                });
                            },
                        );
                    },
                );
            },
        );
    }

    // =========================================================================
    // PAGE 2: AVATARS, IDE & BADGES (2-column layout from avatars_ide_badges.png)
    // =========================================================================
    fn ui_page_avatars_ide(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        let total_w = ui.available_width().max(1220.0);
        let gap = 16.0;
        let left_w = 430.0;
        let right_w = (total_w - left_w - gap).max(740.0);

        ui.allocate_ui_with_layout(
            Vec2::new(total_w, 860.0),
            Layout::left_to_right(Align::TOP),
            |ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // Left Column: Avatars + Role Badges & Tooltips
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, 860.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        section_card(
                            ui,
                            theme,
                            "Avatars & Presence States",
                            Some("Sizes: 48px, 36px, 28px, 20px • Status: Speaking, Online, Muted, Idle"),
                            |ui| {
                                ui.label(RichText::new("48PX PROFILE").size(10.0).strong().color(theme.text_muted));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 18.0;
                                    for (init, st, lbl) in [
                                        ("AS", PresenceStatus::Speaking, "SPEAKING"),
                                        ("DEV", PresenceStatus::Online, "ONLINE"),
                                        ("IK", PresenceStatus::Muted, "MUTED"),
                                        ("ML", PresenceStatus::Away, "AWAY"),
                                        ("ЛО", PresenceStatus::Offline, "OFFLINE"),
                                    ] {
                                        ui.vertical(|ui| {
                                            voxy_presence_avatar(ui, init, 46.0, st);
                                            ui.add_space(4.0);
                                            ui.label(RichText::new(lbl).size(9.5).color(theme.text_muted));
                                        });
                                    }
                                });

                                ui.add_space(10.0);
                                ui.label(RichText::new("36PX CHAT & 28PX ROW").size(10.0).strong().color(theme.text_muted));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 16.0;
                                    voxy_presence_avatar(ui, "AS", 34.0, PresenceStatus::Speaking);
                                    voxy_presence_avatar(ui, "DEV", 34.0, PresenceStatus::Online);
                                    voxy_presence_avatar(ui, "IK", 26.0, PresenceStatus::Muted);
                                    voxy_presence_avatar(ui, "A", 20.0, PresenceStatus::Online);
                                    ui.label(RichText::new("inline tag").size(12.0).color(theme.text_muted));
                                });

                                ui.add_space(10.0);
                                ui.label(RichText::new("COLLABORATIVE PEER STACK").size(10.0).strong().color(theme.text_muted));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    voxy_avatar_group(
                                        ui,
                                        &[
                                            ("AS", PresenceStatus::Speaking),
                                            ("IK", PresenceStatus::Online),
                                            ("ML", PresenceStatus::Online),
                                            ("OV", PresenceStatus::Away),
                                            ("KP", PresenceStatus::Online),
                                            ("DB", PresenceStatus::Online),
                                            ("AN", PresenceStatus::Online),
                                        ],
                                        30.0,
                                        3,
                                    );
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new("7 connected to voice canvas")
                                            .size(12.0)
                                            .color(theme.text_muted),
                                    );
                                });

                                ui.add_space(10.0);
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            voxy_presence_avatar(ui, "AS", 28.0, PresenceStatus::Online);
                                            ui.vertical(|ui| {
                                                ui.label(
                                                    RichText::new("artem_dev")
                                                        .strong()
                                                        .size(13.0)
                                                        .color(theme.text_highlight),
                                                );
                                                ui.label(
                                                    RichText::new("Rust Engine Maintainer")
                                                        .size(11.0)
                                                        .color(theme.text_muted),
                                                );
                                            });
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                voxy_status_tag(ui, "ONLINE", theme.status_online);
                                            });
                                        });
                                    });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Role Badges & Hotkey Tooltips",
                            Some("User permission tags and rich contextual hover hints"),
                            |ui| {
                                ui.label(RichText::new("COMMUNITY ROLE PILLS").size(10.0).strong().color(theme.text_muted));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    voxy_role_pill(ui, "OWNER", Palette::AMBER_500);
                                    voxy_role_pill(ui, "ADMIN", Palette::RED_500);
                                    voxy_role_pill(ui, "MOD", Palette::BLUE_500);
                                    voxy_role_pill(ui, "GUEST", Palette::GRAY_500);
                                    voxy_role_pill(ui, "BOT", Palette::PURPLE_500);
                                });

                                ui.add_space(10.0);
                                ui.label(RichText::new("AUDIO & NETWORK TELEMETRY PILLS").size(10.0).strong().color(theme.text_muted));
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    voxy_status_tag(ui, "Direct P2P", theme.status_online);
                                    voxy_status_tag(ui, "256 kbps", theme.info);
                                    voxy_status_tag(ui, "48.0 kHz", theme.text_primary);
                                    voxy_status_tag(ui, "LOSSLESS", theme.accent);
                                });

                                ui.add_space(10.0);
                                ui.label(RichText::new("HOVER TOOLTIPS WITH SHORTCUTS").size(10.0).strong().color(theme.text_muted));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    Frame::new()
                                        .fill(theme.bg_card)
                                        .stroke(Stroke::new(1.0, theme.border_default))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(Margin::symmetric(10, 6))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new("Mute microphone").size(12.0));
                                                voxy_kbd(ui, "⌥M");
                                            });
                                        });
                                    Frame::new()
                                        .fill(theme.bg_card)
                                        .stroke(Stroke::new(1.0, theme.border_default))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(Margin::symmetric(10, 6))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new("Toggle Screen Share").size(12.0));
                                                voxy_kbd(ui, "⌥S");
                                            });
                                        });
                                });

                                ui.add_space(10.0);
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("WebRTC Direct Mesh Channel")
                                                    .strong()
                                                    .size(13.0)
                                                    .color(theme.text_highlight),
                                            );
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                voxy_status_tag(ui, "CONNECTED", theme.status_online);
                                            });
                                        });
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new("End-to-end encrypted packet stream routed directly between peers without middle relay servers.")
                                                .size(11.5)
                                                .color(theme.text_muted),
                                        );
                                        ui.separator();
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Packets: 1.4k/s").size(11.0).color(theme.text_muted));
                                            ui.label(RichText::new("• Loss: 0.0%").size(11.0).color(theme.text_muted));
                                            ui.label(RichText::new("• RTT: 12 ms").size(11.0).color(theme.text_muted));
                                            ui.label(RichText::new("• Opus 256k").size(11.0).color(theme.text_muted));
                                        });
                                    });
                            },
                        );
                    },
                );

                // Right Column: Rust Code Editor & Diff Engine
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, 860.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        section_card(
                            ui,
                            theme,
                            "Rust Code Editor & Diff Engine (Desktop IDE Shell)",
                            Some("Syntax highlighted code view with line numbers, Git modifications (+ / M / -) and status bar"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_canvas)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(0))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        // Top tab bar
                                        Frame::new()
                                            .fill(theme.bg_surface)
                                            .inner_margin(Margin::symmetric(10, 6))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    voxy_segmented_tabs(
                                                        ui,
                                                        &mut self.active_ide_tab,
                                                        &[
                                                            (0, "mixer.rs", None),
                                                            (1, "pipeline.rs", None),
                                                            (2, "Cargo.toml", None),
                                                        ],
                                                    );
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            voxy_unread_badge(ui, 3, false);
                                                            voxy_status_tag(ui, "git: main", theme.accent);
                                                        },
                                                    );
                                                });
                                            });

                                        // Code lines with diff gutter
                                        let code_lines: [(usize, Option<char>, &str, Color32); 22] = [
                                            (1, None, "// Multi-source peer audio mixer and WebRTC frame buffer dispatcher", theme.text_muted),
                                            (2, None, "use std::sync::Arc;", theme.info),
                                            (3, None, "use wgpu::{util::DeviceExt, Buffer, Device, Queue};", theme.info),
                                            (4, None, "", theme.text_primary),
                                            (5, None, "pub struct AudioPipeline {", theme.text_highlight),
                                            (6, Some('+'), "    staging_buffer: Buffer,", theme.status_online),
                                            (7, Some('+'), "    sample_rate: u32,", theme.status_online),
                                            (8, None, "    channel_count: usize,", theme.text_primary),
                                            (9, None, "}", theme.text_highlight),
                                            (10, None, "", theme.text_primary),
                                            (11, None, "impl AudioPipeline {", theme.text_highlight),
                                            (12, None, "    pub fn new(device: &Device, rate: u32) -> Self {", theme.accent_light),
                                            (13, Some('~'), "        let buffer_size = (rate as u64) * 2 * 4;", theme.warning),
                                            (14, None, "        let staging = device.create_buffer_init(&wgpu::BufferInitDescriptor {", theme.text_primary),
                                            (15, None, "            label: Some(\"Voice Staging Ring\"),", theme.accent_muted),
                                            (16, None, "            contents: &vec![0u8; buffer_size as usize],", theme.text_primary),
                                            (17, None, "            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,", theme.text_primary),
                                            (18, None, "        });", theme.text_primary),
                                            (19, Some('-'), "        // Legacy synchronous ring lock removed", theme.danger),
                                            (20, None, "        Self { staging_buffer: staging, sample_rate: rate, channel_count: 2 }", theme.text_primary),
                                            (21, None, "    }", theme.text_highlight),
                                            (22, None, "}", theme.text_highlight),
                                        ];

                                        Frame::new()
                                            .fill(theme.bg_canvas)
                                            .inner_margin(Margin::symmetric(12, 10))
                                            .show(ui, |ui| {
                                                for (ln, diff, code, col) in code_lines {
                                                    let row_bg = match diff {
                                                        Some('+') => Palette::GREEN_ALPHA_15,
                                                        Some('-') => Palette::RED_ALPHA_20,
                                                        Some('~') => Palette::WHITE_ALPHA_05,
                                                        _ => Color32::TRANSPARENT,
                                                    };
                                                    Frame::new()
                                                        .fill(row_bg)
                                                        .inner_margin(Margin::symmetric(4, 2))
                                                        .show(ui, |ui| {
                                                            ui.set_width(ui.available_width());
                                                            ui.horizontal(|ui| {
                                                                ui.add_sized(
                                                                    [28.0, 18.0],
                                                                    egui::Label::new(
                                                                        RichText::new(format!("{ln:>2}"))
                                                                            .monospace()
                                                                            .size(12.0)
                                                                            .color(theme.text_muted),
                                                                    ),
                                                                );
                                                                let marker = diff.map(|c| c.to_string()).unwrap_or_else(|| " ".into());
                                                                ui.add_sized(
                                                                    [16.0, 18.0],
                                                                    egui::Label::new(
                                                                        RichText::new(marker)
                                                                            .monospace()
                                                                            .strong()
                                                                            .size(12.0)
                                                                            .color(col),
                                                                    ),
                                                                );
                                                                ui.label(
                                                                    RichText::new(code)
                                                                        .monospace()
                                                                        .size(12.5)
                                                                        .color(col),
                                                                );
                                                            });
                                                        });
                                                }
                                            });

                                        // Bottom Status Bar
                                        Frame::new()
                                            .fill(theme.bg_surface)
                                            .inner_margin(Margin::symmetric(12, 6))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    voxy_status_tag(ui, "git: main*", theme.accent);
                                                    ui.label(RichText::new("+2 ~1 -1").monospace().size(11.5).color(theme.text_muted));
                                                    ui.add_space(12.0);
                                                    voxy_kbd(ui, "Commit Changes (⌘K)");
                                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                        ui.label(RichText::new("Rust (rust-analyzer)").size(11.5).color(theme.text_muted));
                                                        ui.label(RichText::new("UTF-8 •").size(11.5).color(theme.text_muted));
                                                        ui.label(RichText::new("Spaces: 4 •").size(11.5).color(theme.text_muted));
                                                        ui.label(RichText::new("Ln 14, Col 28 •").monospace().size(11.5).color(theme.text_primary));
                                                    });
                                                });
                                            });
                                    });
                            },
                        );
                    },
                );
            },
        );
    }

    // =========================================================================
    // PAGE 3: ADDONS & PANELS (3-column layout from addons_panels.png)
    // =========================================================================
    fn ui_page_addons_panels(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        let total_w = ui.available_width().max(1340.0);
        let gap = 16.0;
        let col1_w = 600.0;
        let col2_w = 370.0;
        let col3_w = (total_w - col1_w - col2_w - gap * 2.0).max(330.0);

        ui.allocate_ui_with_layout(
            Vec2::new(total_w, 620.0),
            Layout::left_to_right(Align::TOP),
            |ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // Column 1: Preferences / Settings Shell (Two-Column Desktop View)
                ui.allocate_ui_with_layout(
                    Vec2::new(col1_w, 620.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        section_card(
                            ui,
                            theme,
                            "Preferences / Settings Shell (Two-Column Desktop View)",
                            Some("Modal layout for Audio/Video, Shortcuts, Canvas and Engine settings"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.horizontal_top(|ui| {
                                            let content_w = (ui.available_width() - 195.0).max(260.0);
                                            // Sidebar (strictly top_down so items stack vertically!)
                                            ui.allocate_ui_with_layout(
                                                Vec2::new(175.0, 340.0),
                                                Layout::top_down(Align::Min),
                                                |ui| {
                                                    ui.set_width(175.0);
                                                    ui.label(RichText::new("USER SETTINGS").size(10.0).strong().color(theme.text_muted));
                                                    ui.add_space(4.0);
                                                    if voxy_tree_item(ui, 0, None, VoxyIcon::Settings, "My Account & Keys", self.settings_section == 0, None).clicked() {
                                                        self.settings_section = 0;
                                                    }
                                                    ui.add_space(10.0);
                                                    ui.label(RichText::new("APP SETTINGS").size(10.0).strong().color(theme.text_muted));
                                                    ui.add_space(4.0);
                                                    let sections = [
                                                        (1, VoxyIcon::Mic, "Voice & Audio"),
                                                        (2, VoxyIcon::RectShape, "Infinite Canvas"),
                                                        (3, VoxyIcon::Settings, "Keybindings (Ctrl+K)"),
                                                        (4, VoxyIcon::Server, "WebRTC & Relays"),
                                                        (5, VoxyIcon::Palette, "Theme (Espresso)"),
                                                    ];
                                                    for (idx, ic, lbl) in sections {
                                                        if voxy_tree_item(ui, 0, None, ic, lbl, self.settings_section == idx, None).clicked() {
                                                            self.settings_section = idx;
                                                        }
                                                    }
                                                },
                                            );

                                            ui.separator();

                                            // Content Area with bounded width
                                            ui.allocate_ui_with_layout(
                                                Vec2::new(content_w, 340.0),
                                                Layout::top_down(Align::Min),
                                                |ui| {
                                                    ui.set_width(content_w);
                                                ui.label(
                                                    RichText::new("Voice & Audio Settings")
                                                        .strong()
                                                        .size(15.0)
                                                        .color(theme.text_highlight),
                                                );
                                                ui.label(
                                                    RichText::new("Configure local input hardware, software loopbacks and DSP pipeline")
                                                        .size(11.5)
                                                        .color(theme.text_muted),
                                                );
                                                ui.add_space(10.0);

                                                ui.label(RichText::new("INPUT DEVICE").size(10.0).strong().color(theme.text_muted));
                                                ui.add_space(4.0);
                                                let devs = [
                                                    "MacBook Pro Microphone (Built-in CoreAudio)",
                                                    "Shure MV7 USB Podcast Mic",
                                                ];
                                                egui::ComboBox::from_id_salt("pref_input_dev")
                                                    .width(ui.available_width())
                                                    .selected_text(devs[self.pref_device])
                                                    .show_ui(ui, |ui| {
                                                        for (i, d) in devs.iter().enumerate() {
                                                            ui.selectable_value(&mut self.pref_device, i, *d);
                                                        }
                                                    });

                                                ui.add_space(10.0);
                                                ui.add(VoxyPillSlider::new(
                                                    &mut self.pref_input_vol,
                                                    0.0..=100.0,
                                                    "Input Volume",
                                                ));

                                                ui.add_space(10.0);
                                                draw_setting_toggle_row(
                                                    ui,
                                                    theme,
                                                    "Hardware Noise Suppression",
                                                    "Filters background fan, keyboard noise and room reflections",
                                                    &mut self.pref_noise_suppression,
                                                );
                                                ui.add_space(6.0);
                                                draw_setting_toggle_row(
                                                    ui,
                                                    theme,
                                                    "Stereo High-Fidelity Audio",
                                                    "Captures 2-channel sound for instruments and DAW streams",
                                                    &mut self.pref_stereo_hifi,
                                                );

                                                ui.add_space(12.0);
                                                ui.separator();
                                                ui.horizontal(|ui| {
                                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                        let _ = ui.add(VoxyButton::new("Apply").primary().small());
                                                        let _ = ui.add(VoxyButton::new("Reset").small());
                                                    });
                                                });
                                                },
                                            );
                                        });
                                    });
                            },
                        );
                    },
                );

                // Column 2: Message Quick Action Bar + Accordions
                ui.allocate_ui_with_layout(
                    Vec2::new(col2_w, 620.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        section_card(
                            ui,
                            theme,
                            "Message Quick Action Bar (Hover Overlay)",
                            Some("Floating bar anchored to the top-right corner of a chat message"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_default))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::symmetric(8, 4))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            for emo in ["+1", "Fire", "Fav", "+"] {
                                                let _ = ui.add(VoxyButton::new(emo).ghost().small());
                                            }
                                            ui.separator();
                                            for act in ["Reply", "Pin", "...", "Del"] {
                                                let _ = ui.add(VoxyButton::new(act).ghost().small());
                                            }
                                        });
                                    });

                                ui.add_space(14.0);
                                ui.label(
                                    RichText::new("REACTION PILLS UNDER MESSAGE")
                                        .size(10.0)
                                        .strong()
                                        .color(theme.text_muted),
                                );
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    let reactions = ["+1", "Fire", "Top"];
                                    for (idx, emo) in reactions.iter().enumerate() {
                                        let active = self.selected_reaction == idx;
                                        let label = format!("{emo}  {}", self.reaction_counts[idx]);
                                        let btn = if active {
                                            VoxyButton::new(label).primary().small()
                                        } else {
                                            VoxyButton::new(label).small()
                                        };
                                        if ui.add(btn).clicked() {
                                            if active {
                                                self.reaction_counts[idx] =
                                                    self.reaction_counts[idx].saturating_sub(1);
                                            } else {
                                                self.reaction_counts[idx] += 1;
                                            }
                                            self.selected_reaction = idx;
                                        }
                                    }
                                    let _ = ui.add(VoxyButton::new("+").small());
                                });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Collapsible Sections / Accordions",
                            Some("Expandable parameter groups for developer settings"),
                            |ui| {
                                // Accordion 1
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let arrow = if self.acc_jitter_open { "v" } else { ">" };
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(format!(
                                                            "{arrow}  Advanced WebRTC Jitter Buffer"
                                                        ))
                                                        .strong()
                                                        .size(12.5)
                                                        .color(theme.text_highlight),
                                                    )
                                                    .fill(Color32::TRANSPARENT)
                                                    .stroke(Stroke::NONE),
                                                )
                                                .clicked()
                                            {
                                                self.acc_jitter_open = !self.acc_jitter_open;
                                            }
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(RichText::new("Expanded").size(11.0).color(theme.accent));
                                            });
                                        });
                                        if self.acc_jitter_open {
                                            ui.separator();
                                            ui.label(
                                                RichText::new("Minimum frame queue delay for bad packet retransmission.")
                                                    .size(11.5)
                                                    .color(theme.text_muted),
                                            );
                                            ui.add_space(6.0);
                                            Frame::new()
                                                .fill(theme.bg_element)
                                                .corner_radius(CornerRadius::same(6))
                                                .inner_margin(Margin::symmetric(8, 5))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.label(RichText::new("Min Delay: 20 ms • Max Delay: 120 ms").size(11.5));
                                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                            ui.label(RichText::new("Adaptive").size(11.0).color(theme.accent));
                                                        });
                                                    });
                                                });
                                        }
                                    });

                                ui.add_space(8.0);
                                // Accordion 2
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let arrow = if self.acc_wgpu_open { "v" } else { ">" };
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(format!(
                                                            "{arrow}  Hardware Acceleration Pipeline (wgpu)"
                                                        ))
                                                        .strong()
                                                        .size(12.5)
                                                        .color(theme.text_primary),
                                                    )
                                                    .fill(Color32::TRANSPARENT)
                                                    .stroke(Stroke::NONE),
                                                )
                                                .clicked()
                                            {
                                                self.acc_wgpu_open = !self.acc_wgpu_open;
                                            }
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(RichText::new("Metal / Vulkan").size(11.0).color(theme.text_muted));
                                            });
                                        });
                                        if self.acc_wgpu_open {
                                            ui.separator();
                                            ui.label(
                                                RichText::new("Zero-copy texture upload enabled for 60 FPS screen share.")
                                                    .size(11.5)
                                                    .color(theme.text_muted),
                                            );
                                        }
                                    });
                            },
                        );
                    },
                );

                // Column 3: Splitters, Scrollbars, Color Swatch Bar
                ui.allocate_ui_with_layout(
                    Vec2::new(col3_w, 620.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        section_card(
                            ui,
                            theme,
                            "Panel Splitters & Resize Handles",
                            Some("Vertical / Horizontal column dividing rails"),
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new("VERTICAL SPLITTER").size(9.5).strong().color(theme.text_muted));
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            draw_splitter_preview(ui, theme, false, "Default");
                                            ui.add_space(16.0);
                                            draw_splitter_preview(ui, theme, true, "Dragging");
                                        });
                                    });
                                    ui.add_space(16.0);
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new("HORIZONTAL SPLITTER").size(9.5).strong().color(theme.text_muted));
                                        ui.add_space(24.0);
                                        let (r, _) = ui.allocate_exact_size(Vec2::new(110.0, 12.0), Sense::hover());
                                        let p = ui.painter();
                                        p.line_segment([Pos2::new(r.left(), r.center().y), Pos2::new(r.right(), r.center().y)], Stroke::new(2.0, theme.border_default));
                                        p.rect_filled(Rect::from_center_size(r.center(), Vec2::new(24.0, 6.0)), CornerRadius::same(3), theme.accent);
                                        ui.add_space(4.0);
                                        ui.label(RichText::new("Bottom Drawer").size(11.0).color(theme.text_muted));
                                    });
                                });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Minimal System Scrollbars",
                            Some("Thin 4px & 6px tracks matching Endless aesthetic"),
                            |ui| {
                                ui.horizontal(|ui| {
                                    draw_scrollbar_preview(ui, theme, 4.0, "4px SLIM", theme.border_default);
                                    ui.add_space(24.0);
                                    draw_scrollbar_preview(ui, theme, 6.0, "6px HOVER", theme.accent);
                                    ui.add_space(24.0);
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new("HORIZONTAL TRACK").size(9.5).strong().color(theme.text_muted));
                                        ui.add_space(16.0);
                                        let (r, _) = ui.allocate_exact_size(Vec2::new(120.0, 6.0), Sense::hover());
                                        ui.painter().rect_filled(r, CornerRadius::same(3), theme.bg_element);
                                        ui.painter().rect_filled(
                                            Rect::from_min_size(Pos2::new(r.left() + 24.0, r.top()), Vec2::new(48.0, 6.0)),
                                            CornerRadius::same(3),
                                            theme.accent,
                                        );
                                        ui.add_space(6.0);
                                        ui.label(RichText::new("Code View Scroll").size(11.0).color(theme.text_muted));
                                    });
                                });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Canvas Color Swatch Bar",
                            Some("Palette strip for drawing tool, notes and node coloring"),
                            |ui| {
                                let swatches = [
                                    Palette::GREEN_500,
                                    Palette::GREEN_300,
                                    Palette::BLUE_500,
                                    Palette::PURPLE_500,
                                    Palette::AMBER_500,
                                    Palette::RED_500,
                                    Palette::WHITE,
                                    Palette::GRAY_500,
                                ];
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            for (i, col) in swatches.iter().enumerate() {
                                                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                                                if resp.clicked() {
                                                    self.selected_swatch = i;
                                                }
                                                let p = ui.painter();
                                                p.circle_filled(rect.center(), 9.0, *col);
                                                if self.selected_swatch == i {
                                                    p.circle_stroke(rect.center(), 11.5, Stroke::new(1.5, theme.text_highlight));
                                                }
                                            }
                                        });
                                    });
                            },
                        );
                    },
                );
            },
        );
    }

    // =========================================================================
    // PAGE 4: MEDIA, TELEMETRY & UPLOADS (3-column layout from media_telemetry_uploads.png)
    // =========================================================================
    fn ui_page_media_telemetry(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        let total_w = ui.available_width().max(1340.0);
        let gap = 16.0;
        let col_w = (total_w - gap * 2.0) / 3.0;

        ui.allocate_ui_with_layout(
            Vec2::new(total_w, 860.0),
            Layout::left_to_right(Align::TOP),
            |ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // Column 1: Media Grid + File Upload Dropzone & Queue
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 860.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        section_card(
                            ui,
                            theme,
                            "Media Grid & Image Picker (Aspect 1:1)",
                            Some("Selected states, hover preview, uploading tile and avatar badges"),
                            |ui| {
                                let tile_w = ((ui.available_width() - 16.0) / 3.0).floor();
                                let tiles = [
                                    ("avatar_main.png", "Selected", theme.accent),
                                    ("board_diagram.jpg", "Preview", theme.text_muted),
                                    ("canvas_v3.png", "Preview", theme.info),
                                    ("Uploading...", "68%", theme.accent),
                                    ("Upload Failed", "File > 10 MB", theme.danger),
                                    ("Loading...", "Skeleton", theme.text_subtle),
                                ];
                                for row in 0..2 {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        for col in 0..3 {
                                            let idx = row * 3 + col;
                                            let (name, badge, col_accent) = tiles[idx];
                                            let selected = self.selected_media_idx == idx;
                                            let (rect, resp) = ui.allocate_exact_size(
                                                Vec2::new(tile_w, 108.0),
                                                Sense::click(),
                                            );
                                            if resp.clicked() {
                                                self.selected_media_idx = idx;
                                            }
                                            let p = ui.painter();
                                            p.rect_filled(
                                                rect,
                                                theme.radius,
                                                if selected {
                                                    Palette::GREEN_ALPHA_15
                                                } else {
                                                    theme.bg_card
                                                },
                                            );
                                            p.rect_stroke(
                                                rect,
                                                theme.radius,
                                                Stroke::new(
                                                    if selected { 1.5 } else { 1.0 },
                                                    if selected {
                                                        theme.accent
                                                    } else {
                                                        theme.border_subtle
                                                    },
                                                ),
                                                StrokeKind::Inside,
                                            );
                                            p.text(
                                                Pos2::new(rect.center().x, rect.top() + 34.0),
                                                Align2::CENTER_CENTER,
                                                "IMG",
                                                FontId::proportional(22.0),
                                                col_accent,
                                            );
                                            p.text(
                                                Pos2::new(rect.center().x, rect.bottom() - 28.0),
                                                Align2::CENTER_CENTER,
                                                name,
                                                FontId::proportional(11.0),
                                                theme.text_primary,
                                            );
                                            p.text(
                                                Pos2::new(rect.center().x, rect.bottom() - 13.0),
                                                Align2::CENTER_CENTER,
                                                badge,
                                                FontId::proportional(10.0),
                                                col_accent,
                                            );
                                        }
                                    });
                                    ui.add_space(8.0);
                                }
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "File Upload Dropzone & Queue Items",
                            Some("Drag and drop target area and upload status cards"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_default))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::symmetric(16, 20))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.vertical_centered(|ui| {
                                            ui.label(RichText::new("UP").size(22.0).color(theme.accent));
                                            ui.label(
                                                RichText::new("Drag files here to upload")
                                                    .strong()
                                                    .size(13.5)
                                                    .color(theme.text_highlight),
                                            );
                                            ui.label(
                                                RichText::new("Rust source files, images, logs or audio samples up to 50 MB")
                                                    .size(11.0)
                                                    .color(theme.text_muted),
                                            );
                                        });
                                    });

                                ui.add_space(10.0);
                                draw_upload_row(
                                    ui,
                                    theme,
                                    "RS",
                                    "audio_dsp_engine.rs",
                                    "2.4 MB of 5.2 MB • 45%",
                                    Some(0.45),
                                    theme.accent,
                                    "✕",
                                );
                                ui.add_space(6.0);
                                draw_upload_row(
                                    ui,
                                    theme,
                                    "SVG",
                                    "network_topology.svg",
                                    "340 KB • Upload complete",
                                    None,
                                    theme.status_online,
                                    "DONE",
                                );
                                ui.add_space(6.0);
                                draw_upload_row(
                                    ui,
                                    theme,
                                    "RAW",
                                    "raw_audio_stream.wav",
                                    "Connection reset by peer",
                                    None,
                                    theme.danger,
                                    "RETRY",
                                );
                            },
                        );
                    },
                );

                // Column 2: Bar Chart + Sparkline + Radial Gauges
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 860.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        section_card(
                            ui,
                            theme,
                            "Telemetry Bar Chart (Audio Packet Rate)",
                            Some("Time-series histogram with interactive peak hover tooltip"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Packets Sent / Sec").strong().size(12.5));
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(RichText::new("Average: 820 p/s").size(11.5).color(theme.accent));
                                            });
                                        });
                                        ui.add_space(8.0);
                                        let bars = [0.35, 0.52, 0.72, 0.45, 0.95, 0.65, 0.82, 0.58, 0.42, 0.62, 0.76, 0.54];
                                        let (rect, _) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 130.0),
                                            Sense::hover(),
                                        );
                                        let p = ui.painter();
                                        let gap_b = 6.0;
                                        let bw = ((rect.width() - gap_b * (bars.len() as f32 - 1.0)) / bars.len() as f32).max(6.0);
                                        for (i, &val) in bars.iter().enumerate() {
                                            let bh = rect.height() * val;
                                            let x = rect.left() + i as f32 * (bw + gap_b);
                                            let r = Rect::from_min_size(
                                                Pos2::new(x, rect.bottom() - bh),
                                                Vec2::new(bw, bh),
                                            );
                                            let col = if i == 4 {
                                                theme.accent
                                            } else {
                                                Palette::GREEN_ALPHA_35
                                            };
                                            p.rect_filled(r, CornerRadius::same(4), col);
                                        }
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("10:00").size(10.0).color(theme.text_muted));
                                            ui.add_space(50.0);
                                            ui.label(RichText::new("PEAK").size(10.0).strong().color(theme.accent));
                                            ui.add_space(60.0);
                                            ui.label(RichText::new("10:30").size(10.0).color(theme.text_muted));
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(RichText::new("NOW").size(10.0).color(theme.text_muted));
                                            });
                                        });
                                    });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Real-Time Waveform & Sparkline",
                            Some("Continuous audio buffer monitoring with live pulse dot"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Bandwidth Throughput").strong().size(12.5));
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(RichText::new("256.0 kbps • Live").size(11.5).color(theme.status_online));
                                            });
                                        });
                                        ui.add_space(6.0);
                                        let pts_norm = [0.45, 0.52, 0.48, 0.62, 0.70, 0.58, 0.65, 0.78, 0.72, 0.84, 0.76, 0.88];
                                        let (rect, _) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 64.0),
                                            Sense::hover(),
                                        );
                                        let p = ui.painter();
                                        let step = rect.width() / (pts_norm.len() - 1) as f32;
                                        let pts: Vec<Pos2> = pts_norm
                                            .iter()
                                            .enumerate()
                                            .map(|(i, &v)| {
                                                Pos2::new(
                                                    rect.left() + i as f32 * step,
                                                    rect.bottom() - v * rect.height(),
                                                )
                                            })
                                            .collect();
                                        p.add(egui::Shape::line(pts.clone(), Stroke::new(2.0, theme.status_online)));
                                        if let Some(&last) = pts.last() {
                                            p.circle_filled(last, 4.5, theme.status_online);
                                        }
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("−60 sec").size(10.0).color(theme.text_muted));
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(RichText::new("CURRENT").size(10.0).color(theme.text_muted));
                                            });
                                        });
                                    });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Hardware & Network Radial Gauges",
                            Some("Calibrated status arcs: Green (Normal), Blue (Buffer), Amber (Jitter)"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(14))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 28.0;
                                            draw_radial_gauge_with_sub(ui, theme, 0.74, "74%", "DSP Core", "1.8 ms latency", theme.status_online);
                                            draw_radial_gauge_with_sub(ui, theme, 0.38, "38%", "Ring Buffer", "96 / 256 smp", theme.info);
                                            draw_radial_gauge_with_sub(ui, theme, 0.25, "1.2ms", "Net Jitter", "Stable", theme.warning);
                                        });
                                    });
                            },
                        );
                    },
                );

                // Column 3: Voice Note Player + Content Skeletons + Quick Telemetry Cards
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 860.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        section_card(
                            ui,
                            theme,
                            "Voice Note & Audio Waveform Player",
                            Some("Voice message player bubble with scrub bars and speed pill"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let play_lbl = if self.voice_playing { "Pause" } else { "Play" };
                                            if ui.add(VoxyButton::new(play_lbl).primary().icon()).clicked() {
                                                self.voice_playing = !self.voice_playing;
                                            }
                                            ui.vertical(|ui| {
                                                let bars = [12.0, 20.0, 10.0, 24.0, 16.0, 8.0, 26.0, 18.0, 12.0, 22.0, 14.0, 26.0, 18.0, 10.0, 20.0, 14.0];
                                                let (w_rect, _) = ui.allocate_exact_size(Vec2::new(210.0, 28.0), Sense::hover());
                                                let p = ui.painter();
                                                for (i, &bh) in bars.iter().enumerate() {
                                                    let x = w_rect.left() + i as f32 * 13.0;
                                                    let r = Rect::from_center_size(
                                                        Pos2::new(x + 2.0, w_rect.center().y),
                                                        Vec2::new(3.0, bh),
                                                    );
                                                    let col = if i < 6 { theme.accent } else { theme.border_default };
                                                    p.rect_filled(r, CornerRadius::same(1), col);
                                                }
                                                ui.label(RichText::new("0:42 / 1:30").size(11.0).color(theme.text_muted));
                                            });
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                let speeds = ["1.0×", "1.5×", "2.0×"];
                                                if ui.add(VoxyButton::new(speeds[self.voice_speed_idx]).small()).clicked() {
                                                    self.voice_speed_idx = (self.voice_speed_idx + 1) % speeds.len();
                                                }
                                            });
                                        });
                                    });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Content Skeletons (Placeholder Loaders)",
                            Some("Pre-render pulse shapes for cards, user rows and chat threads"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            let (c_rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                                            ui.painter().circle_filled(c_rect.center(), 16.0, theme.bg_element);
                                            ui.vertical(|ui| {
                                                let (r1, _) = ui.allocate_exact_size(Vec2::new(140.0, 10.0), Sense::hover());
                                                ui.painter().rect_filled(r1, CornerRadius::same(4), theme.bg_element);
                                                ui.add_space(4.0);
                                                let (r2, _) = ui.allocate_exact_size(Vec2::new(90.0, 8.0), Sense::hover());
                                                ui.painter().rect_filled(r2, CornerRadius::same(4), theme.bg_surface);
                                            });
                                        });
                                    });
                                ui.add_space(8.0);
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        for w in [220.0, 180.0, 130.0] {
                                            let (r, _) = ui.allocate_exact_size(Vec2::new(w, 9.0), Sense::hover());
                                            ui.painter().rect_filled(r, CornerRadius::same(4), theme.bg_element);
                                            ui.add_space(5.0);
                                        }
                                    });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Quick Telemetry Cards (Stats Matrix)",
                            Some("Summary dashboard tiles for room ping, loss and uptime"),
                            |ui| {
                                let tile_w = ((ui.available_width() - 16.0) / 3.0).floor();
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    draw_stat_tile(ui, theme, tile_w, "AVG LATENCY", "12 ms", "Optimal P2P", theme.status_online);
                                    draw_stat_tile(ui, theme, tile_w, "PACKET LOSS", "0.0 %", "Zero dropouts", theme.status_online);
                                    draw_stat_tile(ui, theme, tile_w, "ACTIVE PEERS", "8 / 16", "Mesh connected", theme.info);
                                });
                                ui.add_space(8.0);
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("Audio Pipeline Status: Healthy")
                                                    .size(12.0)
                                                    .color(theme.status_online),
                                            );
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(
                                                    RichText::new("Uptime: 4h 12m")
                                                        .size(11.5)
                                                        .color(theme.text_muted),
                                                );
                                            });
                                        });
                                    });
                            },
                        );
                    },
                );
            },
        );
    }
}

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
