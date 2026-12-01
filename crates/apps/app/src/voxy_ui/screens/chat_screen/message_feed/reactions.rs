use crate::voxy_ui::ReactionKind;
use crate::voxy_ui::theme::VoxyTheme;
use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use egui::{CornerRadius, Frame, Margin, RichText, Sense, Stroke, Ui, Vec2};

pub fn draw_reaction_pill(
    ui: &mut Ui,
    kind: ReactionKind,
    count: u32,
    mine: bool,
    is_own: bool,
    theme: &VoxyTheme,
) -> egui::Response {
    let accent_c = kind.accent(theme);
    let bg = if mine {
        accent_c.linear_multiply(0.22)
    } else if is_own {
        theme.bg_element
    } else {
        theme.bg_card
    };
    let stroke_col = if mine { accent_c } else { theme.border_subtle };
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, stroke_col))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (ir, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                paint_icon(
                    ui.painter(),
                    ir,
                    kind.icon(),
                    if mine { accent_c } else { theme.text_primary },
                );
                ui.label(RichText::new(format!("{count}")).size(11.0).color(if mine {
                    theme.text_highlight
                } else {
                    theme.text_primary
                }));
            });
        })
        .response
        .interact(Sense::click())
}

pub fn apply_reaction_toggle(reactions: &mut Vec<(ReactionKind, u32, bool)>, kind: ReactionKind) {
    if let Some((_, cnt, mine)) = reactions.iter_mut().find(|(k, _, _)| *k == kind) {
        if *mine {
            *mine = false;
            *cnt = cnt.saturating_sub(1);
        } else {
            *mine = true;
            *cnt += 1;
        }
        reactions.retain(|(_, c, _)| *c > 0);
    } else {
        reactions.push((kind, 1, true));
    }
}
