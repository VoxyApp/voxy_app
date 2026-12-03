use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, RichText, Sense,
    Stroke, StrokeKind, Ui, Vec2,
};

use lib_utils::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
use crate::media::VideoStatus;
use crate::media::{AudioStatus, MediaController};
use crate::voxy_ui::VoxyTheme;
use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{
    PresenceStatus, VoxyButton, VoxyPillSlider, voxy_checkbox, voxy_presence_avatar,
    voxy_segmented_tabs, voxy_status_tag, voxy_switch,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::voxy_ui::screens::camera::CameraUiState;
use crate::voxy_ui::theme::Palette;
use crate::voxy_ui::{AppScreen, DataManager, ScreenNavAction};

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
    pub pending_nav: Option<ScreenNavAction>,
}

impl Default for VoiceUiState {
    fn default() -> Self {
        Self {
            address: "https://127.0.0.1:54321".to_string(),
            selected_channel: "General".into(),
            channels: vec!["General".into(), "Gaming".into(), "Music".into()],
            participants: vec![
                VoiceParticipant {
                    name: "Аня Соколова".into(),
                    volume: 0.85,
                },
                VoiceParticipant {
                    name: "Кирилл Петров".into(),
                    volume: 0.90,
                },
                VoiceParticipant {
                    name: "Дмитрий Волков".into(),
                    volume: 0.70,
                },
            ],
            pending_nav: None,
        }
    }
}

impl VoiceUiState {
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        media: &mut MediaController,
        dm: &mut DataManager,
        #[cfg(not(target_arch = "wasm32"))] camera: &mut CameraUiState,
    ) {
        voxy_common::alloc_scope!("screen::voice");
        let theme = VoxyTheme::current(ui);

        if dm.call().call.cam_setup_open {
            self.ui_camera_setup_screen(ui, media, dm, &theme);
            show_user_inspector_window(ui.ctx(), dm, &mut self.pending_nav);
            return;
        }

        if dm.call().call.active {
            self.ui_active_call_screen(
                ui,
                media,
                dm,
                #[cfg(not(target_arch = "wasm32"))]
                camera,
                &theme,
            );
            show_user_inspector_window(ui.ctx(), dm, &mut self.pending_nav);
            return;
        }

        // Вкладка звонка не должна оставаться с заглушкой после выхода из звонка
        dm.call().call.close_voice_tab_requested = true;
        self.pending_nav = Some(ScreenNavAction::CloseScreen(
            crate::voxy_ui::AppScreen::Voice,
        ));
        return;

        show_user_inspector_window(ui.ctx(), dm, &mut self.pending_nav);
        ui.ctx().request_repaint_after(Duration::from_millis(350));
    }

    fn ui_camera_setup_screen(
        &mut self,
        ui: &mut Ui,
        media: &mut MediaController,
        dm: &mut DataManager,
        theme: &VoxyTheme,
    ) {
        ui.horizontal(|ui| {
            if ui
                .add(VoxyButton::new("< Назад в звонок").small())
                .clicked()
            {
                dm.call().call.cam_setup_open = false;
            }
            ui.heading("Настройка камеры");
        });
        ui.separator();
        ui.add_space(8.0);

        Frame::new()
            .fill(theme.bg_card)
            .stroke(Stroke::new(1.0, theme.border_subtle))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                let (prev_r, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 140.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(prev_r, CornerRadius::same(10), theme.bg_canvas);
                p.rect_stroke(
                    prev_r,
                    CornerRadius::same(10),
                    Stroke::new(1.0, theme.accent),
                    StrokeKind::Inside,
                );
                let cam_c = prev_r.center() - Vec2::new(0.0, 10.0);
                p.circle_filled(cam_c, 24.0, theme.bg_avatar);
                p.text(
                    cam_c,
                    Align2::CENTER_CENTER,
                    &dm.auth().profile.initials,
                    FontId::proportional(15.0),
                    theme.text_highlight,
                );
                p.text(
                    Pos2::new(prev_r.center().x, prev_r.bottom() - 20.0),
                    Align2::CENTER_CENTER,
                    if dm.call().call.cam_blur_bg {
                        "Превью камеры • Размытие фона ВКЛ"
                    } else {
                        "Превью камеры • Готово к включению"
                    },
                    FontId::proportional(11.5),
                    theme.accent_light,
                );

                ui.add_space(12.0);
                let devices = ["FaceTime HD Camera (Built-in)", "Logitech StreamCam 1080p"];
                ui.label(
                    RichText::new("УСТРОЙСТВО КАМЕРЫ")
                        .size(10.0)
                        .strong()
                        .color(theme.text_muted),
                );
                egui::ComboBox::from_id_salt("call_cam_device")
                    .width(ui.available_width())
                    .selected_text(devices[dm.call().call.cam_device_idx])
                    .show_ui(ui, |ui| {
                        for (i, d) in devices.iter().enumerate() {
                            ui.selectable_value(&mut dm.call().call.cam_device_idx, i, *d);
                        }
                    });

                ui.add_space(8.0);
                voxy_segmented_tabs(
                    ui,
                    &mut dm.call().call.cam_resolution_idx,
                    &[(0, "720p 30fps", None), (1, "1080p 60fps", None)],
                );

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    voxy_checkbox(ui, &mut dm.call().call.cam_mirror, "Зеркалить видео");
                    ui.add_space(12.0);
                    voxy_switch(ui, &mut dm.call().call.cam_blur_bg);
                    ui.label("Размытие фона");
                });

                ui.add_space(14.0);
                if ui
                    .add(
                        VoxyButton::new("Включить камеру в звонке")
                            .primary()
                            .full_width(ui),
                    )
                    .clicked()
                {
                    dm.call().call.cam_enabled = true;
                    dm.call().call.cam_setup_open = false;
                    #[cfg(not(target_arch = "wasm32"))]
                    media.request_camera_connect();
                }
            });
    }

    /// Единый экран звонка с масштабируемой центрированной сеткой участников (как в Discord)
    fn ui_active_call_screen(
        &mut self,
        ui: &mut Ui,
        media: &mut MediaController,
        dm: &mut DataManager,
        #[cfg(not(target_arch = "wasm32"))] camera: &mut CameraUiState,
        theme: &VoxyTheme,
    ) {
        let now = ui.input(|i| i.time);
        let elapsed = (now - dm.call().call.started_at).max(0.0) as u64;
        let mins = elapsed / 60;
        let secs = elapsed % 60;

        ui.horizontal(|ui| {
            let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
            paint_icon(ui.painter(), ic_r, VoxyIcon::Phone, theme.status_online);
            ui.heading(&dm.call().call.peer_name);
            voxy_status_tag(ui, &format!("{mins:02}:{secs:02}"), theme.status_online);
            if dm.call().call.is_server_call {
                voxy_status_tag(ui, "СЕРВЕР", theme.info);
            }
        });
        ui.separator();

        let controls_h = 46.0;
        let stage_h = (ui.available_height() - controls_h - 10.0).max(180.0);

        let speaker_count = dm.call().call.participants.len().max(1);
        let speaking_idx = ((now / 2.6) as usize) % speaker_count;

        // Основной режим: масштабируемая и выровненная по центру сетка участников (как в Discord)
        Frame::new()
            .fill(theme.bg_card)
            .stroke(Stroke::new(1.0, theme.border_subtle))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height((stage_h - 30.0).max(120.0));
                self.render_discord_centered_grid(ui, dm, speaking_idx, theme);
            });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let mic_label = if dm.call().call.mic_muted {
                "Микрофон выкл"
            } else {
                "Микрофон вкл"
            };
            let mic_btn = if dm.call().call.mic_muted {
                VoxyButton::new(mic_label).danger()
            } else {
                VoxyButton::new(mic_label)
            };
            if ui.add(mic_btn).clicked() {
                dm.call().call.mic_muted = !dm.call().call.mic_muted;
            }

            let cam_label = if dm.call().call.cam_enabled {
                "Выключить камеру"
            } else {
                "Камера"
            };
            let cam_btn = if dm.call().call.cam_enabled {
                VoxyButton::new(cam_label).primary()
            } else {
                VoxyButton::new(cam_label)
            };
            if ui.add(cam_btn).clicked() {
                if dm.call().call.cam_enabled {
                    dm.call().call.cam_enabled = false;
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        media.disconnect_camera();
                        camera.detach();
                    }
                } else {
                    dm.call().call.cam_setup_open = true;
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(VoxyButton::new("Завершить").danger()).clicked() {
                    dm.end_call();
                    media.disconnect_audio();
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        media.disconnect_camera();
                        camera.detach();
                    }
                }
            });
        });

        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }

    /// Масштабируемая и выровненная по центру сетка карточек участников (как в Discord)
    fn render_discord_centered_grid(
        &self,
        ui: &mut Ui,
        dm: &mut DataManager,
        speaking_idx: usize,
        theme: &VoxyTheme,
    ) {
        let avail_w = ui.available_width();
        let avail_h = ui.available_height();
        let total = dm.call().call.participants.len().max(1);

        let cols = if total <= 1 {
            1
        } else if avail_w >= 540.0 && total >= 3 {
            3
        } else {
            2
        };
        let rows = (total + cols - 1) / cols;

        let gap = 10.0;
        let tile_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).clamp(130.0, 260.0);
        let tile_h = ((avail_h - gap * (rows as f32 - 1.0)) / rows as f32).clamp(74.0, 170.0);
        let avatar_sz = (tile_h * 0.42).clamp(32.0, 56.0);

        let grid_total_h = rows as f32 * tile_h + (rows as f32 - 1.0) * gap;
        let top_pad = ((avail_h - grid_total_h) * 0.5).max(0.0);

        let mut clicked_participant: Option<(String, [f32; 2])> = None;

        ui.add_space(top_pad);
        for row in 0..rows {
            let start = row * cols;
            let end = (start + cols).min(total);
            let row_count = end - start;
            let row_w = row_count as f32 * tile_w + (row_count as f32 - 1.0) * gap;
            let left_pad = ((avail_w - row_w) * 0.5).max(0.0);

            ui.horizontal(|ui| {
                ui.add_space(left_pad);
                ui.spacing_mut().item_spacing.x = gap;

                for idx in start..end {
                    let name = dm.call().call.participants[idx].clone();
                    let cam_enabled = dm.call().call.cam_enabled;
                    let cam_blur_bg = dm.call().call.cam_blur_bg;
                    let is_speaking = idx == speaking_idx;
                    let init: String = name
                        .split_whitespace()
                        .filter_map(|w| w.chars().next())
                        .take(2)
                        .collect::<String>()
                        .to_uppercase();
                    let init = if init.is_empty() { "U".into() } else { init };

                    let tile_resp = Frame::new()
                        .fill(if is_speaking {
                            Color32::from_rgb(0x1b, 0x33, 0x26)
                        } else {
                            theme.bg_element
                        })
                        .stroke(Stroke::new(
                            if is_speaking { 1.8 } else { 1.0 },
                            if is_speaking {
                                theme.status_online
                            } else {
                                theme.border_subtle
                            },
                        ))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_width((tile_w - 18.0).max(90.0));
                            ui.set_height((tile_h - 18.0).max(56.0));
                            ui.vertical_centered(|ui| {
                                let inner_top = ((tile_h - avatar_sz - 44.0) * 0.5).max(2.0);
                                ui.add_space(inner_top);
                                if idx == 0 && cam_enabled {
                                    let (cr, _) = ui.allocate_exact_size(
                                        Vec2::splat(avatar_sz + 14.0),
                                        Sense::hover(),
                                    );
                                    ui.painter().rect_filled(
                                        cr,
                                        CornerRadius::same(12),
                                        theme.bg_element,
                                    );
                                    ui.painter().rect_stroke(
                                        cr,
                                        CornerRadius::same(12),
                                        Stroke::new(1.5, theme.accent),
                                        egui::StrokeKind::Inside,
                                    );
                                    ui.painter().text(
                                        cr.center(),
                                        egui::Align2::CENTER_CENTER,
                                        if cam_blur_bg { "CAM (BLUR)" } else { "CAM" },
                                        egui::FontId::proportional(11.5),
                                        theme.accent_light,
                                    );
                                } else {
                                    voxy_presence_avatar(
                                        ui,
                                        &init,
                                        avatar_sz,
                                        if is_speaking {
                                            PresenceStatus::Speaking
                                        } else {
                                            PresenceStatus::Online
                                        },
                                    );
                                }
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(&name)
                                        .strong()
                                        .size(12.5)
                                        .color(theme.text_highlight),
                                );
                                ui.label(
                                    RichText::new(if is_speaking {
                                        "говорит..."
                                    } else {
                                        "в звонке"
                                    })
                                    .size(10.5)
                                    .color(if is_speaking {
                                        theme.accent_light
                                    } else {
                                        theme.text_muted
                                    }),
                                );
                            });
                        })
                        .response
                        .interact(Sense::click());

                    if tile_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if tile_resp.clicked() {
                        let c = tile_resp.rect.center();
                        clicked_participant = Some((name, [c.x, c.y]));
                    }
                }
            });

            if row + 1 < rows {
                ui.add_space(gap);
            }
        }

        if let Some((name, pos)) = clicked_participant {
            dm.inspect_user_at(&name, Some(pos));
        }
    }
}
pub fn show_user_inspector_window(
    ctx: &egui::Context,
    dm: &mut DataManager,
    pending_nav: &mut Option<ScreenNavAction>,
) {
    voxy_common::alloc_scope!("screen::user_inspector");
    let Some(mut popup) = dm.ui().inspected_user.clone() else {
        return;
    };

    let mut open = true;
    let mut start_chat_with: Option<String> = None;

    let win_id = egui::Id::new(("participant_card_win", &popup.name, dm.ui().inspect_seq));
    let mut win_builder = egui::Window::new("Карточка участника")
        .id(win_id)
        .order(egui::Order::Foreground)
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(320.0);

    if let Some([ax, ay]) = popup.anchor_pos {
        let sw = ctx.input(|i| i.raw.screen_rect.map(|r| r.width()).unwrap_or(1280.0));
        let sh = ctx.input(|i| i.raw.screen_rect.map(|r| r.height()).unwrap_or(800.0));
        let px = (ax + 12.0).clamp(12.0, (sw - 340.0).max(12.0));
        let py = (ay - 90.0).clamp(36.0, (sh - 340.0).max(36.0));
        win_builder = win_builder.default_pos(egui::Pos2::new(px, py));
    } else {
        win_builder = win_builder.anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO);
    }

    let inner_res = win_builder.show(ctx, |ui| {
        let theme = VoxyTheme::current(ui);

        ui.horizontal(|ui| {
            voxy_presence_avatar(ui, &popup.initials, 46.0, PresenceStatus::Online);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(&popup.name)
                        .strong()
                        .size(15.5)
                        .color(theme.text_highlight),
                );
                ui.label(
                    RichText::new(&popup.username)
                        .size(12.0)
                        .color(theme.accent_light),
                );
                ui.label(
                    RichText::new(&popup.status_text)
                        .size(11.0)
                        .color(theme.text_muted),
                );
            });
        });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.add(VoxyButton::new("Начать чат").primary()).clicked() {
                start_chat_with = Some(popup.name.clone());
            }
            let det_label = if popup.detailed_open {
                "Скрыть детали"
            } else {
                "О пользователе"
            };
            if ui.add(VoxyButton::new(det_label)).clicked() {
                popup.detailed_open = !popup.detailed_open;
            }
        });

        ui.add_space(10.0);
        ui.label(
            RichText::new("ЗАМЕТКИ")
                .size(10.0)
                .strong()
                .color(theme.text_muted),
        );
        ui.add_space(4.0);
        let note_entry = dm.ui().user_notes.entry(popup.name.clone()).or_default();
        ui.add(
            egui::TextEdit::multiline(note_entry)
                .desired_rows(2)
                .desired_width(ui.available_width())
                .hint_text("Добавьте личную заметку об участнике..."),
        );

        if popup.detailed_open {
            ui.add_space(10.0);
            ui.separator();
            ui.label(
                RichText::new("О ПОЛЬЗОВАТЕЛЕ И НАСТРОЙКИ ЗВУКА")
                    .size(10.0)
                    .strong()
                    .color(theme.text_muted),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("Роль: {}", popup.role))
                    .size(12.0)
                    .color(theme.text_primary),
            );
            ui.add_space(6.0);
            let mut pct = popup.volume * 100.0;
            if ui
                .add(
                    VoxyPillSlider::new(&mut pct, 0.0..=150.0, "Громкость участника")
                        .enabled(!popup.muted_locally),
                )
                .changed()
            {
                popup.volume = (pct / 100.0).clamp(0.0, 1.5);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                voxy_switch(ui, &mut popup.muted_locally);
                ui.label("Заглушить локально для себя");
            });
        }
    });

    let seq_id = egui::Id::new("voxy_inspector_opened_seq");
    let prev_seq = ctx.memory(|m| m.data.get_temp::<u64>(seq_id)).unwrap_or(0);
    if prev_seq != dm.ui().inspect_seq {
        ctx.memory_mut(|m| m.data.insert_temp(seq_id, dm.ui().inspect_seq));
    } else if open && start_chat_with.is_none() {
        if let Some(ir) = &inner_res {
            let card_rect = ir.response.rect;
            let clicked_outside = ctx.input(|i| {
                if i.pointer.any_click() {
                    if let Some(pos) = i.pointer.interact_pos().or(i.pointer.latest_pos()) {
                        return !card_rect.contains(pos);
                    }
                }
                false
            });
            if clicked_outside {
                open = false;
            }
        }
    }

    if let Some(target_name) = start_chat_with {
        let cid = dm.open_or_create_chat_for_user(&target_name);
        dm.ui().inspected_user = None;
        ctx.memory_mut(|m| m.surrender_focus(win_id));
        *pending_nav = Some(ScreenNavAction::OpenChat(cid));
    } else if open {
        dm.ui().inspected_user = Some(popup);
    } else {
        dm.ui().inspected_user = None;
        ctx.memory_mut(|m| m.surrender_focus(win_id));
    }
}
