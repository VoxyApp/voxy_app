//! Sub-store decomposition of the former `DataManager` god-object.
//!
//! `DataManager` (2351 lines, 28 pub fields) is being split into narrow
//! stores that each own a cohesive slice of UI state. This module holds
//! the new store types; `data_manager.rs` holds the legacy `DataManager`
//! facade for backward compatibility during migration.

pub mod auth;
pub mod call;
pub mod chat;
pub mod message_view;
pub mod server;
pub mod ui;

pub use auth::{AuthState, AuthStore, UserProfile};
pub use call::{ActiveCallState, CallStore, VoiceParticipant};
pub use chat::{ChatPreview, ChatStore, ChatTab, ContactItem, GroupMember, ReadReceipt};
pub use message_view::MessageViewStore;
pub use server::{ServerChannel, ServerChannelKind, ServerItem, ServerStore};
pub use ui::{
    FilePreviewState, InspectedUserPopup, MediaGalleryItem, NotificationItem, PaneContextState,
    PreviewMediaKind, SearchContext, UiStore,
};
