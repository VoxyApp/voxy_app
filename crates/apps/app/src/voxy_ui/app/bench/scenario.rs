pub const BENCH_SCENARIO_COUNT: usize = 8;

use crate::voxy_ui::{app::registry, AppScreen, VoxyApp};
use voxy_dock::{ComponentRef, Layout};

pub fn label(idx: usize) -> &'static str {
    match idx {
        0 => "логин",
        1 => "регистрация",
        2 => "тотп",
        3 => "главный (без чата)",
        4 => "открытый чат",
        5 => "открыты 2 чата (split)",
        6 => "открыты 2 чата (вкладки)",
        7 => "открыты 2 чата (вертикальный split)",
        _ => "?",
    }
}

pub fn apply(app: &mut VoxyApp, idx: usize) {
    let chat1_id = app
        .state
        .data
        .chats()
        .chats
        .first()
        .map(|c| c.id)
        .unwrap_or(1);
    let chat2_id = app
        .state
        .data
        .chats()
        .chats
        .get(1)
        .map(|c| c.id)
        .unwrap_or(2);

    match idx {
        0 => {
            app.state.data.set_logged_in(false);
            app.state.auth_screen = AppScreen::Login;
        }
        1 => {
            app.state.data.set_logged_in(false);
            app.state.auth_screen = AppScreen::Register;
        }
        2 => {
            app.state.data.set_logged_in(false);
            app.state.auth_screen = AppScreen::TwoFactor;
        }
        3 => {
            app.state.data.set_logged_in(true);
            app.state.chats.main_chats_selected_id = None;
            app.state.chats.chat_slot_seen = None;
            app.state.chats.selected_chat_id = None;
            let layout = Layout::leaf(ComponentRef::new(registry::COMP_CHATS, 0));
            app.dock.apply_layout(&layout);
        }
        4 => {
            app.state.data.set_logged_in(true);
            app.state.data.select_chat(chat1_id);
            app.state.chats.main_chats_selected_id = Some(chat1_id);
            app.state.chats.chat_slot_seen = None;
            app.state.chats.selected_chat_id = Some(chat1_id);
            app.state.data.ui().green_outline_chat_id = Some(chat1_id);
            let layout = Layout::leaf(ComponentRef::new(registry::COMP_CHATS, 0));
            app.dock.apply_layout(&layout);
        }
        5 => {
            app.state.data.set_logged_in(true);
            app.state.data.select_chat(chat1_id);
            app.state.chats.main_chats_selected_id = Some(chat1_id);
            app.state.chats.chat_slot_seen = None;
            app.state.chats.selected_chat_id = Some(chat1_id);
            let layout = Layout::hsplit(
                &[0.5],
                vec![
                    Layout::leaf(ComponentRef::new(registry::COMP_CHATS, 0)),
                    Layout::leaf(ComponentRef::new(registry::COMP_THREAD, chat2_id)),
                ],
            );
            app.dock.apply_layout(&layout);
        }
        6 => {
            app.state.data.set_logged_in(true);
            app.state.data.select_chat(chat1_id);
            app.state.chats.main_chats_selected_id = Some(chat1_id);
            app.state.chats.chat_slot_seen = None;
            app.state.chats.selected_chat_id = Some(chat1_id);
            app.state.data.ui().green_outline_chat_id = Some(chat1_id);
            let layout = Layout::hsplit(
                &[0.5],
                vec![
                    Layout::leaf(ComponentRef::new(registry::COMP_CHATS, 0)),
                    Layout::tabs([
                        ComponentRef::new(registry::COMP_THREAD, chat1_id),
                        ComponentRef::new(registry::COMP_THREAD, chat2_id),
                    ])
                    .active(1),
                ],
            );
            app.dock.apply_layout(&layout);
        }
        7 => {
            app.state.data.set_logged_in(true);
            app.state.data.select_chat(chat1_id);
            app.state.chats.main_chats_selected_id = Some(chat1_id);
            app.state.chats.chat_slot_seen = None;
            app.state.chats.selected_chat_id = Some(chat1_id);
            app.state.data.ui().green_outline_chat_id = Some(chat1_id);
            let layout = Layout::hsplit(
                &[0.5],
                vec![
                    Layout::leaf(ComponentRef::new(registry::COMP_CHATS, 0)),
                    Layout::vsplit(
                        &[0.5],
                        vec![
                            Layout::leaf(ComponentRef::new(registry::COMP_THREAD, chat1_id)),
                            Layout::leaf(ComponentRef::new(registry::COMP_THREAD, chat2_id)),
                        ],
                    ),
                ],
            );
            app.dock.apply_layout(&layout);
        }
        _ => {}
    }
}
