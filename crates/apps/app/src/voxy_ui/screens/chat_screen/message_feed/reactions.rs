use crate::voxy_ui::data::types::ReactionKind;
use crate::voxy_ui::theme::VoxyTheme;
use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use egui::{Color32, CornerRadius, Frame, Margin, RichText, Sense, Stroke, Ui, Vec2};

/// Visual mapping for a reaction: which icon and which accent color.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ReactionVisual {
    pub icon: VoxyIcon,
    pub accent: Color32,
}

impl ReactionKind {
    /// Returns the icon and accent color for this reaction.
    pub fn visual(self, theme: &VoxyTheme) -> ReactionVisual {
        use crate::voxy_ui::components::icons::VoxyIcon::*;
        let icon = match self {
            ReactionKind::Like => ThumbUp,
            ReactionKind::Heart => Heart,
            ReactionKind::Fire => Flame,
            ReactionKind::Laugh => SmilePlus,
            ReactionKind::Rocket => Rocket,
        };
        let accent = match self {
            ReactionKind::Like => theme.accent,
            ReactionKind::Heart => egui::Color32::from_rgb(0xCF, 0x5C, 0x5C),
            ReactionKind::Fire => egui::Color32::from_rgb(0xE4, 0xA1, 0x08),
            ReactionKind::Laugh => egui::Color32::from_rgb(0xE4, 0xA1, 0x08),
            ReactionKind::Rocket => egui::Color32::from_rgb(0x04, 0x64, 0xC8),
        };
        ReactionVisual { icon, accent }
    }
}

pub fn draw_reaction_pill(
    ui: &mut Ui,
    kind: ReactionKind,
    count: u32,
    mine: bool,
    is_own: bool,
    theme: &VoxyTheme,
) -> egui::Response {
    let ReactionVisual { icon, accent: accent_c } = kind.visual(theme);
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
                    icon,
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
