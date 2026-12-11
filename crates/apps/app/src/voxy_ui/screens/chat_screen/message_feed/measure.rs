use crate::voxy_ui::theme::VoxyTheme;
use crate::voxy_ui::{ChatsScreenState, DataManager, ViewFrame, ViewKey};
use egui::{Align, Layout, Rect, Ui, Vec2};
use lib_protocol::identifiers::MessageId;

/// Невидимый проход: измеряет сообщения окон, у которых ещё нет высоты.
pub fn measure_unseen_messages(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
    key: ViewKey,
    frame: &mut ViewFrame,
) {
    voxy_common::alloc_scope!("feed::measure");
    if frame.messages().all(|m| dm.is_height_known(key, m.id)) {
        return;
    }
    let width = if frame.content_width > 0.0 {
        frame.content_width
    } else {
        (ui.available_width() - 12.0).max(1.0)
    };
    let rect = Rect::from_min_size(ui.cursor().min, Vec2::new(width, 100_000.0));
    let mut probe = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("message_measure_pass")
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min))
            .invisible(),
    );
    let mut measured: Vec<(MessageId, f32)> = Vec::new();
    for msg in frame.messages() {
        if dm.is_height_known(key, msg.id) {
            continue;
        }
        let top = probe.cursor().min.y;
        super::bubble::draw_message_bubble(&mut probe, state, dm, msg, theme, None);
        if msg.is_own {
            // Как в настоящей ленте: статус доставки входит в высоту строки.
            super::bubble::draw_delivery_status(&mut probe, dm, key.0, msg.id, theme);
        }
        probe.add_space(6.0);
        measured.push((msg.id, probe.cursor().min.y - top));
    }
    dm.record_heights(key, &measured);
    dm.refresh_message_view(key, frame);
}
