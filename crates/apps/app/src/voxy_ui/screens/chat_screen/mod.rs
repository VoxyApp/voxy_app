pub mod columns;
pub mod list_items;
pub mod message_feed;
pub mod popups;

use lib_protocol::identifiers::MessageId;
use lib_utils::time::Duration;
use voxy_dock::ComponentCx;

use crate::voxy_ui::app::registry::AppEnvState;
use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{
    PresenceStatus, TransferState, VoxyButton, VoxyTextInput, WaveformStyle, voxy_audio_waveform,
    voxy_presence_avatar, voxy_status_tag,
};
use crate::voxy_ui::theme::{Palette, VoxyTheme};
use crate::voxy_ui::{
    AppScreen, AuthState, BottomNavTab, ChatMessageItem, ChatPreview, ChatTab, ContactItem,
    ConvKey, DataManager, FilePreviewState, GroupMember, InspectedUserPopup, MediaGalleryItem,
    MessageAttachment, MessageView, NotificationItem, PreviewMediaKind, ReactionKind, ReadReceipt,
    ScreenNavAction, SearchContext, ServerChannel, ServerChannelKind, ServerItem, UploadQueueItem,
    UserProfile, ViewFrame, ViewKey, ViewReport, VoiceParticipant,
};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, Response,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};

pub struct ChatsScreenState {
    pub active_filter: ChatTab,
    pub active_nav: BottomNavTab,
    pub selected_chat_id: Option<u64>,
    pub main_chats_selected_id: Option<u64>,
    pub narrow_dialog_open: bool,
    pub attach_menu_open: bool,
    pub attach_menu_chat_id: Option<u64>,
    pub staged_files: Vec<(String, String)>,
    pub draft_message: String,
    pub playing_voice_msg_id: Option<MessageId>,
    pub open_settings_requested: bool,
    pub requested_search_context: Option<SearchContext>,
    pub open_group_profile_id: Option<u64>,
    pub start_call_for_chat: Option<(u64, String)>,
    pub start_server_call: Option<(u64, String)>,
    pub open_call_screen_requested: bool,
    pub open_chat_from_mention: Option<u64>,
    pub reset_call_requested: bool,
}

impl Default for ChatsScreenState {
    fn default() -> Self {
        Self {
            active_filter: ChatTab::All,
            active_nav: BottomNavTab::Chats,
            selected_chat_id: None,
            main_chats_selected_id: None,
            narrow_dialog_open: false,
            attach_menu_open: false,
            attach_menu_chat_id: None,
            staged_files: Vec::new(),
            draft_message: String::new(),
            playing_voice_msg_id: None,
            open_settings_requested: false,
            requested_search_context: None,
            open_group_profile_id: None,
            start_call_for_chat: None,
            start_server_call: None,
            open_call_screen_requested: false,
            open_chat_from_mention: None,
            reset_call_requested: false,
        }
    }
}

pub fn show_chats_screen(ui: &mut Ui, cx: &mut ComponentCx<'_, '_, AppEnvState<'_>>) {
    voxy_common::alloc_scope!("chat::screen");
    let theme = VoxyTheme::current(ui);
    cx.env.state.app.chats.selected_chat_id = cx.env.state.app.chats.main_chats_selected_id;

    let has_inline_preview = cx
        .env
        .state
        .app
        .data
        .ui()
        .file_preview
        .as_ref()
        .map(|p| matches!(p.kind, PreviewMediaKind::Text))
        .unwrap_or(false);

    ui.set_clip_rect(ui.max_rect());
    Frame::new()
        .fill(theme.bg_canvas)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let total_w = ui.available_width();
            let total_h = ui.available_height();

            let avail_h = ui.available_height().max(120.0);
            let _ = has_inline_preview;
            let preview_w = 0.0;
            let main_w = if preview_w > 0.0 {
                (total_w - preview_w - 12.0).max(320.0)
            } else {
                total_w
            };

            let show_split = main_w >= 480.0;

            ui.allocate_ui_with_layout(
                Vec2::new(total_w, avail_h),
                Layout::left_to_right(Align::TOP),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;

                    ui.allocate_ui_with_layout(
                        Vec2::new(main_w, avail_h),
                        Layout::left_to_right(Align::TOP),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            if show_split {
                                let is_servers =
                                    cx.env.state.app.chats.active_nav == BottomNavTab::Servers;
                                let list_w = if is_servers {
                                    if cx.env.state.app.data.server().server_list_collapsed {
                                        230.0
                                    } else if main_w < 860.0 {
                                        250.0
                                    } else {
                                        310.0
                                    }
                                } else if main_w < 820.0 {
                                    270.0
                                } else {
                                    320.0
                                };
                                let dialog_w = (main_w - list_w - 10.0).max(240.0);

                                ui.allocate_ui_with_layout(
                                    Vec2::new(list_w, avail_h),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        if is_servers {
                                            columns::show_servers_list_column(
                                                ui, cx, &theme, false,
                                            );
                                        } else {
                                            columns::show_chat_list_column(ui, cx, &theme, false);
                                        }
                                    },
                                );
                                ui.allocate_ui_with_layout(
                                    Vec2::new(dialog_w, avail_h),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        let app = &mut cx.env.state.app;
                                        if is_servers {
                                            columns::show_server_channel_dialog_column(
                                                ui,
                                                &mut app.chats,
                                                &mut app.data,
                                                &theme,
                                                false,
                                            );
                                        } else {
                                            columns::show_active_dialog_column(
                                                ui,
                                                &mut app.chats,
                                                &mut app.data,
                                                &theme,
                                                false,
                                            );
                                        }
                                    },
                                );
                            } else if cx.env.state.app.chats.narrow_dialog_open {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(main_w, avail_h),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        let app = &mut cx.env.state.app;
                                        if app.chats.active_nav == BottomNavTab::Servers {
                                            columns::show_server_channel_dialog_column(
                                                ui,
                                                &mut app.chats,
                                                &mut app.data,
                                                &theme,
                                                true,
                                            );
                                        } else {
                                            columns::show_active_dialog_column(
                                                ui,
                                                &mut app.chats,
                                                &mut app.data,
                                                &theme,
                                                true,
                                            );
                                        }
                                    },
                                );
                            } else {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(main_w, avail_h),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        if cx.env.state.app.chats.active_nav
                                            == BottomNavTab::Servers
                                        {
                                            columns::show_servers_list_column(ui, cx, &theme, true);
                                        } else {
                                            columns::show_chat_list_column(ui, cx, &theme, true);
                                        }
                                    },
                                );
                            }
                        },
                    );

                    let _ = preview_w;
                },
            );
            let _ = total_h;
        });
}

pub fn show_single_chat_thread_screen(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    chat_id: u64,
) {
    let theme = VoxyTheme::current(ui);
    let _ = dm.ui().green_outline_chat_id;
    let prev_selected_chat_id = state.selected_chat_id;
    state.selected_chat_id = Some(chat_id);

    let has_inline_preview = dm
        .ui()
        .file_preview
        .as_ref()
        .map(|p| matches!(p.kind, PreviewMediaKind::Text))
        .unwrap_or(false);

    ui.set_clip_rect(ui.max_rect());
    Frame::new()
        .fill(theme.bg_canvas)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let total_w = ui.available_width();

            let avail_h = ui.available_height().max(120.0);
            let _ = has_inline_preview;
            let preview_w = 0.0;
            let dialog_w = if preview_w > 0.0 {
                (total_w - preview_w - 12.0).max(240.0)
            } else {
                total_w
            };

            ui.allocate_ui_with_layout(
                Vec2::new(total_w, avail_h),
                Layout::left_to_right(Align::TOP),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.allocate_ui_with_layout(
                        Vec2::new(dialog_w, avail_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            columns::show_active_dialog_column(ui, state, dm, &theme, false);
                        },
                    );
                    let _ = preview_w;
                },
            );
        });
    state.selected_chat_id = prev_selected_chat_id;
}
