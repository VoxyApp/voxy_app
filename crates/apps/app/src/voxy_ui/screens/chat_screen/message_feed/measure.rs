use crate::voxy_ui::theme::VoxyTheme;
use crate::voxy_ui::{ChatsScreenState, DataManager, ViewFrame, ViewKey};
use egui::{Align, Layout, Rect, Ui, Vec2};
use lib_protocol::identifiers::MessageId;

const MEASURE_BATCH_CAP: usize = 64;

/// `true`: высота меряется тем же кодом, каким строка рисуется (без рывков, но каждое въехавшее
/// сообщение рисуется ещё и в невидимом проходе). `false`: формула `measure_message_row_height`
/// с самокалибровкой по реальным отрисовкам (дешевле по аллокациям, возможны сдвиги в пару px).
const MEASURE_EXACT: bool = true;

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

    let mut batch = [(MessageId::default(), 0.0_f32); MEASURE_BATCH_CAP];
    let mut count = 0usize;
    let mut any_recorded = false;

    for msg in frame.messages() {
        if dm.is_height_known(key, msg.id) {
            continue;
        }
        let h = if MEASURE_EXACT {
            // Меряем тем же кодом, которым строка потом рисуется (пузырь, статус доставки,
            // интервал), чтобы записанная высота совпадала с настоящей.
            let top = probe.cursor().min.y;
            super::bubble::draw_message_bubble(&mut probe, state, dm, msg, theme, None, 0.0);
            if msg.is_own {
                super::bubble::draw_delivery_status(&mut probe, dm, key.0, msg.id, theme);
            }
            probe.add_space(6.0);
            probe.cursor().min.y - top
        } else {
            super::bubble::measure_message_row_height(&mut probe, state, dm, msg, theme)
        };
        batch[count] = (msg.id, h);
        count += 1;
        any_recorded = true;

        if count == MEASURE_BATCH_CAP {
            dm.record_heights(key, &batch[..count]);
            count = 0;
        }
    }

    if count > 0 {
        dm.record_heights(key, &batch[..count]);
    }
    if any_recorded {
        dm.refresh_message_view(key, frame);
    }
}
