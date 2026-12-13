pub const BENCH_SCENARIO_COUNT: usize = 10;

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
        8 => "открыты 3 чата (вертикальный split)",
        9 => "открыты 4 чата (сетка 2×2)",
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
        8 => {
            // 3 чата вертикальным split — 3 ленты, листаются разом (замер «3 чата листаются» на max скорости).
            app.state.data.set_logged_in(true);
            app.state.data.select_chat(chat1_id);
            app.state.chats.main_chats_selected_id = Some(chat1_id);
            app.state.chats.chat_slot_seen = None;
            app.state.chats.selected_chat_id = Some(chat1_id);
            app.state.data.ui().green_outline_chat_id = Some(chat1_id);
            let chat3_id = app.state.data.chats().chats.get(2).map(|c| c.id).unwrap_or(3);
            let layout = Layout::vsplit(
                &[0.33, 0.33],
                vec![
                    Layout::leaf(ComponentRef::new(registry::COMP_THREAD, chat1_id)),
                    Layout::leaf(ComponentRef::new(registry::COMP_THREAD, chat2_id)),
                    Layout::leaf(ComponentRef::new(registry::COMP_THREAD, chat3_id)),
                ],
            );
            app.dock.apply_layout(&layout);
        }
        9 => {
            // 4 чата сеткой 2×2: нужны, чтобы мерить «открыто 4, листаются 1, 2, 3 или все 4».
            app.state.data.set_logged_in(true);
            app.state.data.select_chat(chat1_id);
            app.state.chats.main_chats_selected_id = Some(chat1_id);
            app.state.chats.chat_slot_seen = None;
            app.state.chats.selected_chat_id = Some(chat1_id);
            app.state.data.ui().green_outline_chat_id = Some(chat1_id);
            let chat3_id = app.state.data.chats().chats.get(2).map(|c| c.id).unwrap_or(3);
            let chat4_id = app.state.data.chats().chats.get(3).map(|c| c.id).unwrap_or(4);
            let thread = |id| Layout::leaf(ComponentRef::new(registry::COMP_THREAD, id));
            let layout = Layout::hsplit(
                &[0.5],
                vec![
                    Layout::vsplit(&[0.5], vec![thread(chat1_id), thread(chat2_id)]),
                    Layout::vsplit(&[0.5], vec![thread(chat3_id), thread(chat4_id)]),
                ],
            );
            app.dock.apply_layout(&layout);
        }
        _ => {}
    }
}
