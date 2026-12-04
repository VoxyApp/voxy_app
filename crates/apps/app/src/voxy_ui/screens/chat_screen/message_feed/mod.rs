pub mod bubble;
pub mod conversation;
pub mod measure;
pub mod reactions;

pub use conversation::draw_chat_conversation_pane;

use crate::voxy_ui::theme::VoxyTheme;
use crate::voxy_ui::{ChatsScreenState, ConvKey, DataManager, ReactionKind, ViewKey, ViewReport};
use egui::{RichText, ScrollArea, Ui, Vec2};
use lib_protocol::identifiers::MessageId;
use lib_utils::time::Duration;

/// Лента сообщений на оконной модели.
pub fn draw_message_feed(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
    conv: ConvKey,
    ctx_num_id: u64,
    is_server_channel: bool,
) {
    voxy_common::alloc_scope!("feed::draw");
    let key: ViewKey = (conv, ctx_num_id);
    let pass = ui.ctx().cumulative_frame_nr();
    let now = ui.input(|i| i.time);
    let mut frame = dm.begin_message_view(key, pass, now, ui.available_width());
    let mut retry = false;
    if let Some(error) = dm.message_runtime_error(conv) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(error).color(theme.text_muted));
            retry = ui.button("Повторить загрузку").clicked();
        });
    }
    if retry {
        dm.retry_message_history(conv);
    }
    measure::measure_unseen_messages(ui, state, dm, theme, key, &mut frame);

    let mut area = ScrollArea::vertical()
        .id_salt((
            "unified_chat_feed_scroll",
            is_server_channel,
            ctx_num_id,
            ui.id(),
        ))
        .stick_to_bottom(true)
        .auto_shrink([false, false]);
    if let Some(offset) = frame.scroll_to.take() {
        area = area.vertical_scroll_offset(offset);
    }

    let mut positions = std::mem::take(&mut frame.positions);
    let mut toggle: Option<(MessageId, ReactionKind)> = None;
    let mut content_w = 0.0;
    let output = area.show(ui, |ui| {
        let origin = ui.cursor().min.y;
        let width = ui.available_width();
        content_w = width;

        if frame.above_px > 0.0 {
            ui.allocate_space(Vec2::new(width, frame.above_px));
        }
        if frame.is_empty {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                let text = if frame.loading_older {
                    "Загрузка истории…"
                } else {
                    "Нет сообщений в этом чате."
                };
                ui.label(RichText::new(text).color(theme.text_muted));
            });
        }
        for msg in frame.messages() {
            let top = ui.cursor().min.y - origin;
            if let Some(kind) = bubble::draw_message_bubble(ui, state, dm, msg, theme) {
                toggle = Some((msg.id, kind));
            }
            if msg.is_own {
                bubble::draw_delivery_status(ui, dm, conv, msg.id, theme);
            }
            ui.add_space(6.0);
            positions.push((msg.id, top, ui.cursor().min.y - origin));
        }
        if frame.below_px > 0.0 {
            ui.allocate_space(Vec2::new(width, frame.below_px));
        }
    });

    let needs_frame = dm.end_message_view(
        key,
        ViewReport {
            positions,
            offset: output.state.offset.y,
            viewport_h: output.inner_rect.height(),
            content_h: output.content_size.y,
            content_w,
        },
    );
    if let Some((id, kind)) = toggle {
        dm.update_message(conv, id, |m| {
            reactions::apply_reaction_toggle(&mut m.reactions, kind)
        });
    }
    if needs_frame {
        ui.ctx().request_repaint();
    }
    if dm.history_pending() {
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }
}
