# deslop-please Per-Crate Results

## Crate: app (33 errors)
- 28 field-leak: DataManager fields (auth, call, chats, servers, profile, inspected_user, file_preview, messages_by_chat, notifications, popup_context_rect, search_context, search_query, selected_chat_id, selected_server_channel_id, selected_server_id, server_list_collapsed, upload_queue, user_notes, active_dialog_rect, channel_staged_files, chat_drafts, chat_staged_files, contacts, green_outline_chat_id, group_profile_overlay_chat_id, joined_voice_channel_id, media_gallery)
- 1 field-leak: MediaController::camera_stream
- 3 long-file: data_manager.rs (2351), chat_screen.rs (2929), ui_kit.rs (2916)
- 1 module-cycle: app::voxy_ui::dock::dock2 (area ↔ tree)
- 2 shallow-module: app::media (8/12), app::voxy_ui::components (40/69)

## Crate: lib_bus (1 error)
- 1 module-cycle: command ↔ publisher (2 modules)

## Crate: lib_nats (3 errors)
- 1 module-cycle: client ↔ consumer (2 modules)
- 1 module-cycle: error ↔ message ↔ topic (3 modules)
- 1 tangle: 3 things across 2 modules (NatsClient, CoreConsumer, JsConsumer)

## Crate: lib_protocol (2 errors)
- 1 module-cycle: envelope::payload ↔ envelope::service (2 modules)
- 1 tangle: state::StateWriter ↔ state::guard::ShadowGuard (2 things, 2 modules)

## Crate: lib_transport (5 errors)
- 3 field-leak: SlotState::seq, SlotState::rtp_timestamp, SlotState::enabled
- 1 tangle: stream::Stream ↔ traits::StreamTransport (2 things, 2 modules)
- 1 module-cycle: error ↔ stream ↔ traits (3 modules)

## Crate: service_framework (3 errors)
- 1 wide-directory: src/ holds 17 entries (>15)
- 1 tangle: 12 things across 5 modules (channel, client, command, event, role)
- 1 module-cycle: 5 modules (channel, client, command, event, role)

## Crate: service_auth (3 errors)
- 1 module-cycle: web::log ↔ web::middleware (2 modules)
- 1 module-cycle: db ↔ services ↔ state ↔ web (4 modules)
- 1 tangle: 6 things across 6 modules (client_service, oauth2_service, session_service, token_service, user_service, state)

## Crate: service_voice (2 errors)
- 1 module-cycle: orchestrator ↔ role ↔ streams (3 modules)
- 1 tangle: 3 things across 2 modules

## Clean crates (0 errors)
lib_auth, lib_common, lib_crypto, lib_macros, lib_media, lib_models, lib_sqlx, lib_thread, lib_token, lib_utils, vibraudio, vibravidio, service_messages
