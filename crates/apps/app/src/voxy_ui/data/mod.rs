//! Data types and state stores for the Voxy UI.
//!
//! This module owns all shared UI state types that were formerly in the
//! monolithic `data_manager.rs`. The legacy `DataManager` struct remains in
//! `data_manager.rs` as a facade during migration, but it re-exports from
//! `data::` rather than defining types inline.

pub mod mock;
pub mod message_view;
pub mod types;

pub use mock::{
    FAKE_HISTORY_MESSAGES, MOCK_FIRST_PAGE, MOCK_HISTORY_TOTAL, MOCK_ID_BASE, MOCK_LATENCY_SECS,
    MOCK_OLDER_PAGE, MockHistory, SimpleRng, mock_message, mock_message_id, next_message_id,
};
pub use message_view::{MessageMaster, MessageView, ViewFrame, ViewReport, master_ref, master_mut};
pub use types::{
    ActiveCallState, AppScreen, AuthState, BottomNavTab, ChatMessageItem, ChatPreview, ChatTab,
    ContactItem, ConvKey, FilePreviewState, GroupMember, InspectedUserPopup, MediaGalleryItem,
    MessageAttachment, NotificationItem, PaneContextState, PreviewMediaKind, ReadReceipt,
    ReactionKind, ScreenNavAction, SearchContext, ServerChannel, ServerChannelKind, ServerItem,
    TransferState, UploadQueueItem, UserProfile, ViewKey, VoiceParticipant,
};
