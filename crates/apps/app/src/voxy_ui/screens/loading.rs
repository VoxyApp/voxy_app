use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{
    PresenceStatus, VoxyButton, VoxyPillSlider, VoxyTextInput, voxy_checkbox, voxy_empty_state,
    voxy_presence_avatar, voxy_status_tag, voxy_switch,
};
use crate::voxy_ui::theme::{Palette, VoxyTheme};
use crate::voxy_ui::{
    AppScreen, AuthState, DataManager, ScreenNavAction, SearchContext, ServerChannelKind,
};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};

/// Плавный экран загрузки без дёрганий при переключении статусов
pub fn show_loading_screen(ui: &mut Ui, dm: &mut DataManager) -> Option<ScreenNavAction> {
    let theme = VoxyTheme::current(ui);

    let (dt, t) = ui.input(|i| (i.unstable_dt.clamp(0.004, 0.032), i.time as f32));
    dm.auth().auth.loading_progress = (dm.auth().auth.loading_progress + dt * 0.30).min(1.0);

    let stages = [
        "Проверка учётной записи...",
        "Загрузка списка диалогов...",
        "Подготовка серверов и каналов...",
        "Синхронизация уведомлений...",
        "Открываем чаты...",
    ];
    let step_idx =
        ((dm.auth().auth.loading_progress * (stages.len() as f32)) as usize).min(stages.len() - 1);
    dm.auth().auth.loading_step = step_idx;
    dm.auth().auth.loading_status = stages[step_idx].to_string();

    if dm.auth().auth.loading_progress >= 1.0 {
        dm.auth().auth.logged_in = true;
        return Some(ScreenNavAction::OpenScreen(AppScreen::Chats));
    }

    let avail_h = ui.available_height();
    let top_offset = ((avail_h - 320.0) * 0.45).max(32.0);

    ui.vertical_centered(|ui| {
        ui.add_space(top_offset);
        Frame::new()
            .fill(theme.bg_surface)
            .stroke(Stroke::new(1.0, theme.border_subtle))
            .corner_radius(CornerRadius::same(18))
            .inner_margin(Margin::symmetric(36, 32))
            .show(ui, |ui| {
                ui.set_max_width(420.0);
                ui.vertical_centered(|ui| {
                    let (anim_rect, _) = ui.allocate_exact_size(Vec2::splat(96.0), Sense::hover());
                    {
                        let p = ui.painter();
                        let c = anim_rect.center();
                        let breath = 40.0 + 2.5 * (t * 2.4).sin();
                        p.circle_stroke(c, breath, Stroke::new(1.2, Palette::GREEN_ALPHA_20));

                        for k in 0..6 {
                            let angle = t * 2.2 + (k as f32) * (std::f32::consts::TAU / 6.0);
                            let dot_pos = c + Vec2::new(angle.cos() * 36.0, angle.sin() * 36.0);
                            let alpha = 0.35 + 0.65 * ((k as f32 + 1.0) / 6.0);
                            p.circle_filled(dot_pos, 3.0, theme.accent.linear_multiply(alpha));
                        }

                        let core_rect = Rect::from_center_size(c, Vec2::splat(52.0));
                        p.rect_filled(core_rect, CornerRadius::same(15), theme.bg_card);
                        p.rect_stroke(
                            core_rect,
                            CornerRadius::same(15),
                            Stroke::new(1.5, theme.accent),
                            StrokeKind::Inside,
                        );
                        paint_icon(
                            p,
                            core_rect.shrink(14.0),
                            VoxyIcon::Chat,
                            theme.accent_light,
                        );
                    }

                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("VOXY")
                            .strong()
                            .size(23.0)
                            .color(theme.text_highlight),
                    );
                    ui.add_space(12.0);

                    let bar_w = 290.0;
                    let (bar_rect, _) =
                        ui.allocate_exact_size(Vec2::new(bar_w, 6.0), Sense::hover());
                    {
                        let p = ui.painter();
                        p.rect_filled(bar_rect, CornerRadius::same(3), theme.bg_element);
                        let fill_w =
                            bar_rect.width() * dm.auth().auth.loading_progress.clamp(0.04, 1.0);
                        let fill_rect =
                            Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height()));
                        p.rect_filled(fill_rect, CornerRadius::same(3), theme.accent);
                    }

                    ui.add_space(12.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(320.0, 22.0),
                        Layout::centered_and_justified(egui::Direction::LeftToRight),
                        |ui| {
                            ui.label(
                                RichText::new(&dm.auth().auth.loading_status)
                                    .size(13.0)
                                    .color(theme.text_primary),
                            );
                        },
                    );
                });
            });
    });

    None
}
