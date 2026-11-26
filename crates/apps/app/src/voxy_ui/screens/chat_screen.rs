use std::collections::HashMap;

use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{
    PresenceStatus, VoxyButton, VoxyTextInput, WaveformStyle, voxy_audio_waveform,
    voxy_presence_avatar, voxy_status_tag,
};
use crate::voxy_ui::theme::{Palette, VoxyTheme};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, Response,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChatTab {
    All,
    Personal,
    Work,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BottomNavTab {
    Chats,
    Servers,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReadReceipt {
    None,
    Sent,
    Read,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum ReactionKind {
    Like,
    Fire,
    Heart,
    Rocket,
}

impl ReactionKind {
    pub const ALL: [ReactionKind; 4] = [
        ReactionKind::Like,
        ReactionKind::Fire,
        ReactionKind::Heart,
        ReactionKind::Rocket,
    ];

    pub fn icon(self) -> VoxyIcon {
        match self {
            ReactionKind::Like => VoxyIcon::ThumbUp,
            ReactionKind::Fire => VoxyIcon::Flame,
            ReactionKind::Heart => VoxyIcon::Heart,
            ReactionKind::Rocket => VoxyIcon::Rocket,
        }
    }

    pub fn accent(self, theme: &VoxyTheme) -> Color32 {
        match self {
            ReactionKind::Like => theme.accent,
            ReactionKind::Fire => theme.warning,
            ReactionKind::Heart => theme.danger,
            ReactionKind::Rocket => theme.info,
        }
    }
}

#[derive(Clone, Debug)]
pub enum MessageAttachment {
    VoiceNote {
        duration_secs: u32,
        samples: Vec<f32>,
    },
    File {
        name: String,
        size_label: String,
    },
}

#[derive(Clone, Debug)]
pub struct ChatMessageItem {
    pub id: u64,
    pub author: String,
    pub is_own: bool,
    pub text: String,
    pub timestamp: String,
    pub attachment: Option<MessageAttachment>,
    /// (kind, count, is_selected_by_me)
    pub reactions: Vec<(ReactionKind, u32, bool)>,
}

pub struct ChatPreview {
    pub id: u64,
    pub title: String,
    pub initials: Option<String>,
    pub sender_prefix: Option<String>,
    pub preview_text: String,
    pub is_typing: bool,
    pub timestamp: String,
    pub online: bool,
    pub pinned: bool,
    pub muted: bool,
    pub unread_count: u32,
    pub receipt: ReadReceipt,
    pub category: ChatTab,
}

pub struct ChatsScreenState {
    pub active_filter: ChatTab,
    pub active_nav: BottomNavTab,
    pub selected_chat_id: u64,
    pub chats: Vec<ChatPreview>,
    pub messages_by_chat: HashMap<u64, Vec<ChatMessageItem>>,
    pub next_msg_id: u64,
    pub draft_message: String,
    pub playing_voice_msg_id: Option<u64>,
    pub open_reaction_picker_for_msg: Option<u64>,
    pub open_settings_requested: bool,
}

impl Default for ChatsScreenState {
    fn default() -> Self {
        let mut messages_by_chat = HashMap::new();
        messages_by_chat.insert(
            1,
            vec![
                ChatMessageItem {
                    id: 1,
                    author: "Аня Соколова".into(),
                    is_own: false,
                    text: "Привет! Ты уже видел новый макет интерфейса Voxy?".into(),
                    timestamp: "14:30".into(),
                    attachment: None,
                    reactions: vec![
                        (ReactionKind::Like, 2, true),
                        (ReactionKind::Fire, 1, false),
                    ],
                },
                ChatMessageItem {
                    id: 2,
                    author: "Вы".into(),
                    is_own: true,
                    text: "Да, палитра Espresso с мягкими акцентами #38A169 смотрится отлично."
                        .into(),
                    timestamp: "14:31".into(),
                    attachment: None,
                    reactions: vec![],
                },
                ChatMessageItem {
                    id: 3,
                    author: "Аня Соколова".into(),
                    is_own: false,
                    text: "Записала голосовое по поводу компоновки панелей:".into(),
                    timestamp: "14:32".into(),
                    attachment: Some(MessageAttachment::VoiceNote {
                        duration_secs: 14,
                        samples: vec![
                            0.25, 0.45, 0.72, 0.50, 0.88, 0.64, 0.35, 0.92, 0.76, 0.44, 0.82, 0.58,
                            0.32, 0.68, 0.52, 0.28,
                        ],
                    }),
                    reactions: vec![(ReactionKind::Rocket, 1, false)],
                },
            ],
        );
        messages_by_chat.insert(
            2,
            vec![ChatMessageItem {
                id: 10,
                author: "Кирилл".into(),
                is_own: false,
                text: "Скинул обновлённые токены дизайн-системы, обсудим завтра утром.".into(),
                timestamp: "11:20".into(),
                attachment: Some(MessageAttachment::File {
                    name: "design-tokens.tokens.json".into(),
                    size_label: "20.5 KB".into(),
                }),
                reactions: vec![(ReactionKind::Like, 4, true)],
            }],
        );
        messages_by_chat.insert(
            4,
            vec![ChatMessageItem {
                id: 20,
                author: "Аня Соколова".into(),
                is_own: false,
                text: "Сейчас скину финальные правки по анимации карточек...".into(),
                timestamp: "12:02".into(),
                attachment: None,
                reactions: vec![(ReactionKind::Heart, 1, true)],
            }],
        );

        Self {
            active_filter: ChatTab::All,
            active_nav: BottomNavTab::Chats,
            selected_chat_id: 1,
            messages_by_chat,
            next_msg_id: 100,
            draft_message: String::new(),
            playing_voice_msg_id: None,
            open_reaction_picker_for_msg: None,
            open_settings_requested: false,
            chats: vec![
                ChatPreview {
                    id: 1,
                    title: "Аня Соколова".into(),
                    initials: None,
                    sender_prefix: None,
                    preview_text: "Записала голосовое по поводу компоновки".into(),
                    is_typing: false,
                    timestamp: "14:32".into(),
                    online: true,
                    pinned: true,
                    muted: false,
                    unread_count: 2,
                    receipt: ReadReceipt::Sent,
                    category: ChatTab::Personal,
                },
                ChatPreview {
                    id: 2,
                    title: "Команда дизайна".into(),
                    initials: Some("К".into()),
                    sender_prefix: Some("Кирилл:".into()),
                    preview_text: "обсудим завтра утром".into(),
                    is_typing: false,
                    timestamp: "11:20".into(),
                    online: false,
                    pinned: true,
                    muted: false,
                    unread_count: 0,
                    receipt: ReadReceipt::None,
                    category: ChatTab::Work,
                },
                ChatPreview {
                    id: 3,
                    title: "Кирилл Петров".into(),
                    initials: None,
                    sender_prefix: None,
                    preview_text: "Ок, договорились".into(),
                    is_typing: false,
                    timestamp: "13:10".into(),
                    online: true,
                    pinned: false,
                    muted: false,
                    unread_count: 0,
                    receipt: ReadReceipt::Sent,
                    category: ChatTab::Work,
                },
                ChatPreview {
                    id: 4,
                    title: "Аня Соколова (Live)".into(),
                    initials: None,
                    sender_prefix: None,
                    preview_text: "печатает".into(),
                    is_typing: true,
                    timestamp: "12:03".into(),
                    online: true,
                    pinned: false,
                    muted: false,
                    unread_count: 0,
                    receipt: ReadReceipt::Sent,
                    category: ChatTab::Personal,
                },
                ChatPreview {
                    id: 5,
                    title: "Максим Лебедев".into(),
                    initials: None,
                    sender_prefix: None,
                    preview_text: "Отправил файл, посмотри пожалуйста".into(),
                    is_typing: false,
                    timestamp: "Ср".into(),
                    online: false,
                    pinned: false,
                    muted: false,
                    unread_count: 0,
                    receipt: ReadReceipt::Read,
                    category: ChatTab::Work,
                },
                ChatPreview {
                    id: 6,
                    title: "Мама".into(),
                    initials: None,
                    sender_prefix: None,
                    preview_text: "Позвони, как сможешь".into(),
                    is_typing: false,
                    timestamp: "Сб".into(),
                    online: false,
                    pinned: false,
                    muted: false,
                    unread_count: 0,
                    receipt: ReadReceipt::Read,
                    category: ChatTab::Personal,
                },
                ChatPreview {
                    id: 7,
                    title: "Дмитрий Волков".into(),
                    initials: None,
                    sender_prefix: None,
                    preview_text: "Скинул документы в облако".into(),
                    is_typing: false,
                    timestamp: "Пт".into(),
                    online: false,
                    pinned: false,
                    muted: false,
                    unread_count: 0,
                    receipt: ReadReceipt::Read,
                    category: ChatTab::Work,
                },
                ChatPreview {
                    id: 8,
                    title: "Лена Орлова".into(),
                    initials: None,
                    sender_prefix: None,
                    preview_text: "Спасибо за вчера!".into(),
                    is_typing: false,
                    timestamp: "Sep 13".into(),
                    online: true,
                    pinned: false,
                    muted: true,
                    unread_count: 1,
                    receipt: ReadReceipt::None,
                    category: ChatTab::Personal,
                },
            ],
        }
    }
}

/// Плавная анимация 3 прыгающих точек для статуса «печатает»
fn paint_typing_dots(ui: &mut Ui, color: Color32) {
    let t = ui.input(|i| i.time) as f32;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(26.0, 14.0), Sense::hover());
    let painter = ui.painter();
    for idx in 0..3 {
        let phase = t * 5.2 - (idx as f32) * 0.75;
        let bounce = phase.sin().max(0.0);
        let alpha = (0.4 + 0.6 * bounce).clamp(0.0, 1.0);
        let x = rect.left() + 4.0 + (idx as f32) * 8.0;
        let y = rect.center().y + 1.5 - bounce * 3.5;
        painter.circle_filled(Pos2::new(x, y), 2.1, color.linear_multiply(alpha));
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(40));
}

pub fn show_chats_screen(ui: &mut Ui, state: &mut ChatsScreenState) {
    let theme = VoxyTheme::current(ui);

    Frame::new()
        .fill(theme.bg_canvas)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            let total_w = ui.available_width();
            let total_h = ui.available_height();
            let show_split = total_w >= 680.0;
            let list_w = if show_split { 330.0 } else { total_w };

            ui.allocate_ui_with_layout(
                Vec2::new(total_w, total_h),
                Layout::left_to_right(Align::TOP),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;

                    ui.allocate_ui_with_layout(
                        Vec2::new(list_w, total_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            show_chat_list_column(ui, state, &theme);
                        },
                    );

                    if show_split {
                        let dialog_w = (total_w - list_w - 12.0).max(260.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(dialog_w, total_h),
                            Layout::top_down(Align::Min),
                            |ui| {
                                show_active_dialog_column(ui, state, &theme);
                            },
                        );
                    }
                },
            );
        });
}

fn show_chat_list_column(ui: &mut Ui, state: &mut ChatsScreenState, theme: &VoxyTheme) {
    let full_rect = ui.available_rect_before_wrap();

    let handle_rect = Rect::from_center_size(
        Pos2::new(full_rect.center().x, full_rect.top() + 2.0),
        Vec2::new(32.0, 3.0),
    );
    ui.painter()
        .rect_filled(handle_rect, 1.5, theme.border_default);
    ui.add_space(10.0);

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Чаты")
                .size(22.0)
                .strong()
                .color(theme.text_highlight),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (m_rect, m_resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            let m_col = if m_resp.hovered() {
                theme.text_highlight
            } else {
                theme.text_primary
            };
            for dy in [-5.0, 0.0, 5.0] {
                ui.painter()
                    .circle_filled(m_rect.center() + Vec2::new(0.0, dy), 1.6, m_col);
            }
            if m_resp.clicked() {
                state.open_settings_requested = true;
            }
        });
    });

    ui.add_space(10.0);
    show_filter_tabs(ui, state, theme);
    ui.add_space(8.0);

    let nav_bar_height = 68.0;
    let list_height = (ui.available_height() - nav_bar_height).max(100.0);

    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), list_height),
        Layout::top_down(Align::Min),
        |ui| {
            ScrollArea::vertical()
                .id_salt("chats_sidebar_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut clicked_id = None;
                    let filtered: Vec<&ChatPreview> = state
                        .chats
                        .iter()
                        .filter(|c| match state.active_filter {
                            ChatTab::All => true,
                            other => c.category == other,
                        })
                        .collect();

                    let pinned: Vec<&&ChatPreview> = filtered.iter().filter(|c| c.pinned).collect();
                    let regular: Vec<&&ChatPreview> =
                        filtered.iter().filter(|c| !c.pinned).collect();

                    for chat in &pinned {
                        if show_chat_row(ui, chat, state.selected_chat_id == chat.id, theme)
                            .clicked()
                        {
                            clicked_id = Some(chat.id);
                        }
                    }

                    if !pinned.is_empty() && !regular.is_empty() {
                        ui.add_space(6.0);
                        let (sep_rect, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 1.0),
                            Sense::hover(),
                        );
                        ui.painter().rect_filled(sep_rect, 0.0, theme.border_subtle);
                        ui.add_space(6.0);
                    }

                    for chat in regular {
                        if show_chat_row(ui, chat, state.selected_chat_id == chat.id, theme)
                            .clicked()
                        {
                            clicked_id = Some(chat.id);
                        }
                    }

                    if let Some(id) = clicked_id {
                        state.selected_chat_id = id;
                        state.open_reaction_picker_for_msg = None;
                        if let Some(c) = state.chats.iter_mut().find(|c| c.id == id) {
                            c.unread_count = 0;
                        }
                    }
                });
        },
    );

    ui.add_space(6.0);
    show_floating_bottom_nav(ui, state, theme);
}

fn show_active_dialog_column(ui: &mut Ui, state: &mut ChatsScreenState, theme: &VoxyTheme) {
    let active_chat = state.chats.iter().find(|c| c.id == state.selected_chat_id);
    let title = active_chat
        .map(|c| c.title.clone())
        .unwrap_or_else(|| "Диалог".into());
    let is_online = active_chat.map(|c| c.online).unwrap_or(false);
    let is_typing = active_chat.map(|c| c.is_typing).unwrap_or(false);
    let initials: String = title.chars().take(2).collect();

    Frame::new()
        .fill(theme.bg_surface)
        .stroke(Stroke::new(1.0, theme.border_subtle))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(ui.available_height());

            // 1. Шапка активного диалога (приглушённый статус "в сети" и живой индикатор "печатает")
            ui.horizontal(|ui| {
                voxy_presence_avatar(
                    ui,
                    &initials,
                    36.0,
                    if is_online {
                        PresenceStatus::Online
                    } else {
                        PresenceStatus::Offline
                    },
                );
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(&title)
                            .strong()
                            .size(15.0)
                            .color(theme.text_highlight),
                    );
                    if is_typing {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(
                                RichText::new("печатает")
                                    .size(11.5)
                                    .color(theme.accent_muted),
                            );
                            paint_typing_dots(ui, theme.accent_muted);
                        });
                    } else {
                        ui.label(
                            RichText::new(if is_online {
                                "в сети"
                            } else {
                                "был(а) недавно"
                            })
                            .size(11.5)
                            .color(if is_online {
                                // Мягкий приглушённый зелёный вместо кричащего неона
                                Color32::from_rgb(0x6b, 0x9e, 0x82)
                            } else {
                                theme.text_muted
                            }),
                        );
                    }
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    voxy_status_tag(ui, "E2EE", theme.accent_muted);
                });
            });

            ui.separator();

            // 2. Лента сообщений
            let composer_h = 46.0;
            let feed_h = (ui.available_height() - composer_h - 8.0).max(120.0);
            let chat_id = state.selected_chat_id;

            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), feed_h),
                Layout::top_down(Align::Min),
                |ui| {
                    ScrollArea::vertical()
                        .id_salt(("chat_history_scroll", chat_id))
                        .stick_to_bottom(true)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let msgs = state
                                .messages_by_chat
                                .get(&chat_id)
                                .cloned()
                                .unwrap_or_default();

                            if msgs.is_empty() && !is_typing {
                                ui.add_space(40.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new(
                                            "Нет сообщений в этом чате. Напишите первым!",
                                        )
                                        .color(theme.text_muted),
                                    );
                                });
                            } else {
                                let mut reaction_toggle: Option<(u64, ReactionKind)> = None;
                                for msg in &msgs {
                                    if let Some(kind) = draw_message_bubble(ui, state, msg, theme) {
                                        reaction_toggle = Some((msg.id, kind));
                                    }
                                    ui.add_space(6.0);
                                }

                                // Если собеседник печатает — показываем аккуратное анимированное облачко внизу переписки
                                if is_typing {
                                    ui.add_space(2.0);
                                    Frame::new()
                                        .fill(theme.bg_card)
                                        .stroke(Stroke::new(1.0, theme.border_subtle))
                                        .corner_radius(CornerRadius {
                                            nw: 12,
                                            ne: 12,
                                            se: 12,
                                            sw: 4,
                                        })
                                        .inner_margin(Margin::symmetric(12, 7))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new("печатает")
                                                        .size(11.5)
                                                        .color(theme.text_muted),
                                                );
                                                paint_typing_dots(ui, theme.accent_muted);
                                            });
                                        });
                                }

                                if let Some((msg_id, kind)) = reaction_toggle {
                                    if let Some(list) = state.messages_by_chat.get_mut(&chat_id) {
                                        if let Some(m) = list.iter_mut().find(|m| m.id == msg_id) {
                                            if let Some((_, cnt, mine)) =
                                                m.reactions.iter_mut().find(|(k, _, _)| *k == kind)
                                            {
                                                if *mine {
                                                    *mine = false;
                                                    *cnt = cnt.saturating_sub(1);
                                                } else {
                                                    *mine = true;
                                                    *cnt += 1;
                                                }
                                                m.reactions.retain(|(_, c, _)| *c > 0);
                                            } else {
                                                m.reactions.push((kind, 1, true));
                                            }
                                        }
                                    }
                                }
                            }
                        });
                },
            );

            ui.add_space(6.0);

            // 3. Поле ввода сообщения
            ui.horizontal(|ui| {
                let send_btn_w = 96.0;
                let input_w = (ui.available_width() - send_btn_w - 8.0).max(120.0);
                let resp = VoxyTextInput::new(&mut state.draft_message)
                    .placeholder("Написать сообщение...")
                    .width(input_w)
                    .show(ui);

                let enter_pressed =
                    resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let can_send = !state.draft_message.trim().is_empty();

                if (ui
                    .add(VoxyButton::new("Отправить").primary().enabled(can_send))
                    .clicked()
                    || enter_pressed)
                    && can_send
                {
                    let text = state.draft_message.trim().to_string();
                    state.draft_message.clear();
                    let id = state.next_msg_id;
                    state.next_msg_id += 1;

                    state
                        .messages_by_chat
                        .entry(chat_id)
                        .or_default()
                        .push(ChatMessageItem {
                            id,
                            author: "Вы".into(),
                            is_own: true,
                            text: text.clone(),
                            timestamp: "Сейчас".into(),
                            attachment: None,
                            reactions: vec![],
                        });

                    if let Some(chat) = state.chats.iter_mut().find(|c| c.id == chat_id) {
                        if !chat.is_typing {
                            chat.preview_text = text;
                        }
                        chat.timestamp = "Сейчас".into();
                    }
                }
            });
        });
}

fn draw_telegram_reaction_pill(
    ui: &mut Ui,
    kind: ReactionKind,
    count: u32,
    mine: bool,
    is_own_bubble: bool,
    theme: &VoxyTheme,
) -> Response {
    let accent = kind.accent(theme);
    let bg = if mine {
        if is_own_bubble {
            Color32::from_rgb(0x28, 0x47, 0x37)
        } else {
            accent.linear_multiply(0.22)
        }
    } else if is_own_bubble {
        Color32::from_rgb(0x21, 0x38, 0x2c)
    } else {
        theme.bg_element
    };

    let border = if mine {
        Stroke::new(1.0, accent.linear_multiply(0.5))
    } else {
        Stroke::NONE
    };

    // В стиле Telegram: при count <= 2 показываем иконку + мини-аватар(ы) отреагировавших, иначе число
    let show_avatars = count <= 2;
    let avatars_w = if show_avatars {
        14.0 + (count.saturating_sub(1) as f32) * 9.0
    } else {
        0.0
    };

    let count_galley = if !show_avatars {
        Some(ui.painter().layout_no_wrap(
            count.to_string(),
            FontId::proportional(11.0),
            if mine {
                theme.text_highlight
            } else {
                theme.text_primary
            },
        ))
    } else {
        None
    };

    let content_w = 13.0
        + 5.0
        + if show_avatars {
            avatars_w
        } else {
            count_galley.as_ref().unwrap().size().x
        };
    let desired_size = Vec2::new(content_w + 12.0, 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired_size, Sense::click());

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let draw_bg = if resp.hovered() && !mine {
            theme.bg_hover
        } else {
            bg
        };
        p.rect_filled(rect, CornerRadius::same(11), draw_bg);
        if border != Stroke::NONE {
            p.rect_stroke(rect, CornerRadius::same(11), border, StrokeKind::Inside);
        }

        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + 12.5, rect.center().y),
            Vec2::splat(12.5),
        );
        paint_icon(
            p,
            icon_rect,
            kind.icon(),
            if mine { accent } else { theme.text_primary },
        );

        let right_x = rect.left() + 22.0;
        if show_avatars {
            let av_labels = if mine {
                ["ВЫ", "АС"]
            } else {
                ["АС", "КП"]
            };
            for i in 0..(count as usize).min(2) {
                let c = Pos2::new(right_x + 6.0 + (i as f32) * 9.0, rect.center().y);
                p.circle_filled(c, 7.0, theme.bg_avatar);
                p.circle_stroke(c, 7.0, Stroke::new(1.0, draw_bg));
                p.text(
                    c,
                    Align2::CENTER_CENTER,
                    av_labels[i],
                    FontId::proportional(6.5),
                    theme.text_highlight,
                );
            }
        } else if let Some(galley) = count_galley {
            p.galley(
                Pos2::new(right_x, rect.center().y - galley.size().y * 0.5),
                galley,
                if mine {
                    theme.text_highlight
                } else {
                    theme.text_primary
                },
            );
        }

        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }

    resp
}

fn draw_message_bubble(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    msg: &ChatMessageItem,
    theme: &VoxyTheme,
) -> Option<ReactionKind> {
    let mut toggled_kind = None;
    let max_bubble_w = (ui.available_width() * 0.72).clamp(200.0, 480.0);
    let align = if msg.is_own { Align::Max } else { Align::Min };

    ui.with_layout(Layout::top_down(align), |ui| {
        let fill = if msg.is_own {
            Color32::from_rgb(0x1e, 0x33, 0x28)
        } else {
            theme.bg_card
        };
        let stroke = if msg.is_own {
            Stroke::new(1.0, Color32::from_rgb(0x2a, 0x48, 0x39))
        } else {
            Stroke::new(1.0, theme.border_subtle)
        };
        let rounding = if msg.is_own {
            CornerRadius {
                nw: 14,
                ne: 14,
                sw: 14,
                se: 4,
            }
        } else {
            CornerRadius {
                nw: 14,
                ne: 14,
                se: 14,
                sw: 4,
            }
        };

        let frame_resp = Frame::new()
            .fill(fill)
            .stroke(stroke)
            .corner_radius(rounding)
            .inner_margin(Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.set_max_width(max_bubble_w);

                // Имя автора для входящих сообщений
                if !msg.is_own {
                    ui.label(
                        RichText::new(&msg.author)
                            .strong()
                            .size(11.5)
                            .color(theme.accent_muted),
                    );
                    ui.add_space(1.0);
                }

                // Текст сообщения (если реакций нет — время располагается аккуратно в той же строке справа, как в Telegram)
                if msg.reactions.is_empty() && msg.attachment.is_none() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(
                            RichText::new(&msg.text)
                                .size(13.0)
                                .color(theme.text_primary),
                        );
                        ui.label(
                            RichText::new(if msg.is_own {
                                format!("{}  ✓✓", msg.timestamp)
                            } else {
                                msg.timestamp.clone()
                            })
                            .size(10.0)
                            .color(if msg.is_own {
                                theme.accent_muted
                            } else {
                                theme.text_muted
                            }),
                        );
                    });
                    return;
                }

                ui.label(
                    RichText::new(&msg.text)
                        .size(13.0)
                        .color(theme.text_primary),
                );

                // Вложения: Голосовая заметка или Файл
                if let Some(att) = &msg.attachment {
                    ui.add_space(5.0);
                    match att {
                        MessageAttachment::VoiceNote {
                            duration_secs,
                            samples,
                        } => {
                            let is_playing = state.playing_voice_msg_id == Some(msg.id);
                            Frame::new()
                                .fill(theme.bg_element)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (p_rect, p_resp) = ui
                                            .allocate_exact_size(Vec2::splat(26.0), Sense::click());
                                        ui.painter().rect_filled(
                                            p_rect,
                                            CornerRadius::same(13),
                                            theme.accent,
                                        );
                                        paint_icon(
                                            ui.painter(),
                                            p_rect.shrink(6.5),
                                            if is_playing {
                                                VoxyIcon::Pause
                                            } else {
                                                VoxyIcon::Play
                                            },
                                            theme.text_highlight,
                                        );
                                        if p_resp.clicked() {
                                            state.playing_voice_msg_id =
                                                if is_playing { None } else { Some(msg.id) };
                                        }

                                        let wave_w = (max_bubble_w - 108.0).max(96.0);
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(wave_w, 26.0),
                                            Layout::top_down(Align::Min),
                                            |ui| {
                                                voxy_audio_waveform(
                                                    ui,
                                                    samples,
                                                    WaveformStyle::SymmetricBars,
                                                    is_playing,
                                                    26.0,
                                                );
                                            },
                                        );

                                        ui.label(
                                            RichText::new(format!("0:{duration_secs:02}"))
                                                .monospace()
                                                .size(10.5)
                                                .color(theme.text_muted),
                                        );
                                    });
                                });
                        }
                        MessageAttachment::File { name, size_label } => {
                            Frame::new()
                                .fill(theme.bg_element)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (ic_r, _) = ui
                                            .allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                                        paint_icon(
                                            ui.painter(),
                                            ic_r.shrink(2.0),
                                            VoxyIcon::File,
                                            theme.accent_muted,
                                        );
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(name)
                                                    .strong()
                                                    .size(12.0)
                                                    .color(theme.text_highlight),
                                            );
                                            ui.label(
                                                RichText::new(size_label)
                                                    .size(10.5)
                                                    .color(theme.text_muted),
                                            );
                                        });
                                    });
                                });
                        }
                    }
                }

                // Нижняя строка: ТОЛЬКО существующие реакции (никаких лишних `+`) + время справа
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    for &(kind, count, mine) in &msg.reactions {
                        if draw_telegram_reaction_pill(ui, kind, count, mine, msg.is_own, theme)
                            .clicked()
                        {
                            toggled_kind = Some(kind);
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(if msg.is_own {
                                format!("{}  ✓✓", msg.timestamp)
                            } else {
                                msg.timestamp.clone()
                            })
                            .size(10.0)
                            .color(if msg.is_own {
                                theme.accent_muted
                            } else {
                                theme.text_muted
                            }),
                        );
                    });
                });
            })
            .response;

        let bubble_rect = frame_resp.rect;

        // Двойной клик по облачку — быстрая реакция Like (как в Telegram)
        let interact = ui.interact(
            bubble_rect,
            ui.id().with(("msg_bubble_interact", msg.id)),
            Sense::click(),
        );
        if interact.double_clicked() {
            toggled_kind = Some(ReactionKind::Like);
        }

        // Всплывающая мини-панель реакций ТОЛЬКО при наведении курсора на сообщение (или на саму панель)
        let bar_w = 104.0;
        let bar_h = 26.0;
        let bar_x = if msg.is_own {
            bubble_rect.left() + 4.0
        } else {
            (bubble_rect.right() - bar_w - 4.0).max(bubble_rect.left())
        };
        let bar_rect = Rect::from_min_size(
            Pos2::new(bar_x, bubble_rect.top() - bar_h * 0.65),
            Vec2::new(bar_w, bar_h),
        );
        let hover_zone = bubble_rect.union(bar_rect).expand(4.0);
        let is_hovered = ui.rect_contains_pointer(hover_zone);

        if is_hovered {
            egui::Area::new(ui.id().with(("hover_reactions", msg.id)))
                .order(egui::Order::Foreground)
                .fixed_pos(bar_rect.min)
                .show(ui.ctx(), |ui| {
                    Frame::new()
                        .fill(theme.bg_surface)
                        .stroke(Stroke::new(1.0, theme.border_default))
                        .corner_radius(CornerRadius::same(13))
                        .inner_margin(Margin::symmetric(6, 3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                for kind in ReactionKind::ALL {
                                    let (r_rect, r_resp) =
                                        ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                                    if r_resp.hovered() {
                                        ui.painter().rect_filled(
                                            r_rect,
                                            CornerRadius::same(10),
                                            theme.bg_hover,
                                        );
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    paint_icon(
                                        ui.painter(),
                                        r_rect.shrink(4.0),
                                        kind.icon(),
                                        kind.accent(theme),
                                    );
                                    if r_resp.clicked() {
                                        toggled_kind = Some(kind);
                                    }
                                }
                            });
                        });
                });
        }
    });

    toggled_kind
}

fn show_filter_tabs(ui: &mut Ui, state: &mut ChatsScreenState, theme: &VoxyTheme) {
    let tabs = [
        (ChatTab::All, "Все", 5),
        (ChatTab::Personal, "Личные", 2),
        (ChatTab::Work, "Работа", 3),
    ];

    Frame::new()
        .fill(theme.bg_surface)
        .stroke(Stroke::new(1.0, theme.border_subtle))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(4))
        .show(ui, |ui| {
            let total_w = ui.available_width();
            let tab_w = (total_w - 8.0) / 3.0;

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (tab, label, count) in tabs {
                    let active = state.active_filter == tab;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(tab_w, 30.0), Sense::click());

                    if resp.clicked() {
                        state.active_filter = tab;
                    }

                    if ui.is_rect_visible(rect) {
                        let painter = ui.painter();
                        if active {
                            painter.rect_filled(
                                rect,
                                CornerRadius::same(10),
                                Palette::GREEN_ALPHA_15,
                            );
                            painter.rect_stroke(
                                rect,
                                CornerRadius::same(10),
                                Stroke::new(1.0, Palette::GREEN_ALPHA_35),
                                StrokeKind::Inside,
                            );
                        } else if resp.hovered() {
                            painter.rect_filled(
                                rect,
                                CornerRadius::same(10),
                                Palette::WHITE_ALPHA_03,
                            );
                        }

                        let text_color = if active {
                            theme.text_highlight
                        } else {
                            theme.text_muted
                        };

                        let badge_w = 18.0;
                        let badge_h = 16.0;
                        let gap = 6.0;

                        let galley = painter.layout_no_wrap(
                            label.to_string(),
                            FontId::proportional(13.0),
                            text_color,
                        );
                        let content_w = galley.size().x + gap + badge_w;
                        let start_x = rect.center().x - content_w * 0.5;

                        painter.galley(
                            Pos2::new(start_x, rect.center().y - galley.size().y * 0.5),
                            galley,
                            text_color,
                        );

                        let badge_rect = Rect::from_min_size(
                            Pos2::new(
                                start_x + content_w - badge_w,
                                rect.center().y - badge_h * 0.5,
                            ),
                            Vec2::new(badge_w, badge_h),
                        );
                        let badge_bg = if active {
                            theme.accent
                        } else {
                            theme.bg_element
                        };
                        let badge_fg = if active {
                            theme.text_highlight
                        } else {
                            theme.text_muted
                        };

                        painter.rect_filled(badge_rect, CornerRadius::same(8), badge_bg);
                        painter.text(
                            badge_rect.center(),
                            Align2::CENTER_CENTER,
                            count.to_string(),
                            FontId::proportional(10.0),
                            badge_fg,
                        );
                    }
                }
            });
        });
}

fn show_chat_row(ui: &mut Ui, chat: &ChatPreview, selected: bool, theme: &VoxyTheme) -> Response {
    let row_height = 64.0;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), row_height), Sense::click());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();

        if selected {
            painter.rect_filled(rect, theme.radius, theme.bg_card);
        } else if response.hovered() {
            painter.rect_filled(rect, theme.radius, Palette::WHITE_ALPHA_03);
        }

        let avatar_size = 44.0;
        let avatar_center = Pos2::new(rect.left() + 4.0 + avatar_size * 0.5, rect.center().y);
        let avatar_r = avatar_size * 0.5;

        painter.circle_filled(avatar_center, avatar_r, theme.bg_avatar);

        if let Some(initials) = &chat.initials {
            painter.text(
                avatar_center,
                Align2::CENTER_CENTER,
                initials,
                FontId::proportional(15.0),
                theme.text_primary,
            );
        }

        if chat.online {
            let dot_r = 5.0;
            let dot_pos = avatar_center + Vec2::splat(avatar_r * 0.707);
            painter.circle_filled(dot_pos, dot_r + 2.0, theme.bg_canvas);
            painter.circle_filled(dot_pos, dot_r, theme.status_online);
        }

        let right_x = rect.right() - 6.0;
        let top_y = rect.top() + 14.0;
        let bot_y = rect.bottom() - 14.0;

        let time_left_x = if chat.pinned {
            let pill_w = 56.0;
            let pill_h = 20.0;
            let pill_rect = Rect::from_min_size(
                Pos2::new(right_x - pill_w, top_y - 3.0),
                Vec2::new(pill_w, pill_h),
            );
            painter.rect_filled(pill_rect, CornerRadius::same(10), theme.bg_element);
            paint_icon(
                painter,
                Rect::from_center_size(
                    Pos2::new(pill_rect.left() + 11.0, pill_rect.center().y),
                    Vec2::splat(10.0),
                ),
                VoxyIcon::Pin,
                theme.text_muted,
            );
            painter.text(
                Pos2::new(pill_rect.right() - 7.0, pill_rect.center().y),
                Align2::RIGHT_CENTER,
                &chat.timestamp,
                FontId::proportional(11.0),
                theme.text_muted,
            );
            pill_rect.left() - 6.0
        } else {
            let galley = painter.layout_no_wrap(
                chat.timestamp.clone(),
                FontId::proportional(11.0),
                theme.text_muted,
            );
            let x = right_x - galley.size().x;
            painter.galley(Pos2::new(x, top_y), galley, theme.text_muted);
            x - 6.0
        };

        match chat.receipt {
            ReadReceipt::Sent => {
                painter.text(
                    Pos2::new(time_left_x, top_y + 6.0),
                    Align2::RIGHT_CENTER,
                    "✓",
                    FontId::proportional(12.0),
                    theme.text_muted,
                );
            }
            ReadReceipt::Read => {
                painter.text(
                    Pos2::new(time_left_x, top_y + 6.0),
                    Align2::RIGHT_CENTER,
                    "✓✓",
                    FontId::proportional(12.0),
                    theme.accent,
                );
            }
            ReadReceipt::None => {}
        }

        if chat.unread_count > 0 {
            let badge_r = 9.0;
            let badge_center = Pos2::new(right_x - badge_r, bot_y - 4.0);
            let badge_bg = if chat.muted {
                theme.bg_element
            } else {
                theme.accent
            };
            let badge_fg = if chat.muted {
                theme.text_muted
            } else {
                theme.text_highlight
            };

            painter.circle_filled(badge_center, badge_r, badge_bg);
            painter.text(
                badge_center,
                Align2::CENTER_CENTER,
                chat.unread_count.to_string(),
                FontId::proportional(11.0),
                badge_fg,
            );
        }

        let text_x = rect.left() + avatar_size + 16.0;
        let title_galley = painter.layout_no_wrap(
            chat.title.clone(),
            FontId::proportional(14.5),
            theme.text_highlight,
        );
        let title_end_x = text_x + title_galley.size().x;
        painter.galley(
            Pos2::new(text_x, top_y - 1.0),
            title_galley,
            theme.text_highlight,
        );

        if chat.muted {
            paint_icon(
                painter,
                Rect::from_center_size(
                    Pos2::new(title_end_x + 12.0, top_y + 7.0),
                    Vec2::splat(12.0),
                ),
                VoxyIcon::SpeakerMute,
                theme.text_muted,
            );
        }

        // Анимированный индикатор «печатает...» в строке списка чатов
        if chat.is_typing {
            let t = ui.input(|i| i.time) as f32;
            let dot_count = ((t * 2.5) as usize % 3) + 1;
            let animated_label = format!("печатает{}", ".".repeat(dot_count));
            painter.text(
                Pos2::new(text_x, bot_y - 3.0),
                Align2::LEFT_CENTER,
                animated_label,
                FontId::proportional(13.0),
                theme.accent_muted,
            );
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(180));
        } else {
            let mut cur_x = text_x;
            if let Some(sender) = &chat.sender_prefix {
                let s_galley = painter.layout_no_wrap(
                    format!("{} ", sender),
                    FontId::proportional(13.0),
                    theme.text_primary,
                );
                cur_x += s_galley.size().x;
                painter.galley(
                    Pos2::new(text_x, bot_y - 10.0),
                    s_galley,
                    theme.text_primary,
                );
            }

            let max_preview_w = (right_x - 28.0 - cur_x).max(40.0);
            let mut job = egui::text::LayoutJob::simple_singleline(
                chat.preview_text.clone(),
                FontId::proportional(13.0),
                theme.text_muted,
            );
            job.wrap.max_width = max_preview_w;
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;

            let preview_galley = painter.layout_job(job);
            painter.galley(
                Pos2::new(cur_x, bot_y - 10.0),
                preview_galley,
                theme.text_muted,
            );
        }
    }

    response
}

fn show_floating_bottom_nav(ui: &mut Ui, state: &mut ChatsScreenState, theme: &VoxyTheme) {
    let items = [
        (BottomNavTab::Chats, VoxyIcon::Chat, "Чаты", Some(8)),
        (BottomNavTab::Servers, VoxyIcon::Server, "Сервера", Some(3)),
        (
            BottomNavTab::Settings,
            VoxyIcon::Settings,
            "Настройки",
            None,
        ),
    ];

    let bar_width = (ui.available_width() - 16.0).min(314.0);
    let offset_x = ((ui.available_width() - bar_width) * 0.5).max(0.0);

    ui.horizontal(|ui| {
        ui.add_space(offset_x);
        Frame::new()
            .fill(theme.bg_surface)
            .stroke(Stroke::new(1.0, theme.border_subtle))
            .corner_radius(CornerRadius::same(18))
            .inner_margin(Margin::same(5))
            .show(ui, |ui| {
                let item_w = (bar_width - 18.0) / 3.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (tab, icon, label, badge) in items {
                        let active = state.active_nav == tab;
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(item_w, 46.0), Sense::click());

                        if resp.clicked() {
                            state.active_nav = tab;
                            if tab == BottomNavTab::Settings {
                                state.open_settings_requested = true;
                            }
                        }

                        if ui.is_rect_visible(rect) {
                            let painter = ui.painter();
                            if active {
                                painter.rect_filled(
                                    rect,
                                    CornerRadius::same(13),
                                    Palette::GREEN_ALPHA_15,
                                );
                                painter.rect_stroke(
                                    rect,
                                    CornerRadius::same(13),
                                    Stroke::new(1.0, Palette::GREEN_ALPHA_35),
                                    StrokeKind::Inside,
                                );
                            }

                            let fg = if active {
                                theme.text_highlight
                            } else {
                                theme.text_muted
                            };

                            paint_icon(
                                painter,
                                Rect::from_center_size(
                                    Pos2::new(rect.center().x, rect.top() + 16.0),
                                    Vec2::splat(15.0),
                                ),
                                icon,
                                fg,
                            );

                            painter.text(
                                Pos2::new(rect.center().x, rect.bottom() - 10.0),
                                Align2::CENTER_CENTER,
                                label,
                                FontId::proportional(10.5),
                                fg,
                            );

                            if let Some(count) = badge {
                                let b_pos = Pos2::new(rect.center().x + 14.0, rect.top() + 10.0);
                                let b_bg = if active {
                                    theme.accent
                                } else {
                                    theme.bg_element
                                };
                                let b_fg = if active {
                                    theme.text_highlight
                                } else {
                                    theme.text_muted
                                };

                                painter.circle_filled(b_pos, 7.5, b_bg);
                                painter.text(
                                    b_pos,
                                    Align2::CENTER_CENTER,
                                    count.to_string(),
                                    FontId::proportional(9.5),
                                    b_fg,
                                );
                            }
                        }
                    }
                });
            });
    });
}
