pub mod components;
pub mod data;
pub mod data_manager;
pub mod dock;
pub mod messages;
pub mod screens;
pub mod theme;

pub use data::message_view::{MessageView, ViewFrame, ViewReport};
pub use data::types::{
    ActiveCallState, AppScreen, AuthState, BottomNavTab, ChatMessageItem, ChatPreview, ChatTab,
    ContactItem, ConvKey, FilePreviewState, GroupMember, InspectedUserPopup,
    MediaGalleryItem, MessageAttachment, NotificationItem, PaneContextState,
    PreviewMediaKind, ReactionKind, ReadReceipt, ScreenNavAction, SearchContext, ServerChannel,
    ServerChannelKind, ServerItem, UploadQueueItem, UserProfile, ViewKey,
    VoiceParticipant,
};
pub use data_manager::DataManager;
pub use dock::node::{
    Component as Dock2Component, ComponentKind as Dock2ComponentKind, SurfaceKey as Dock2SurfaceKey,
};
pub use dock::{DockArea, DockTree, DragState as Dock2DragState};
pub use dock::{Component, DockRenderer, DragState, SurfaceKey};
pub use messages::{MessageWindow, WINDOW_SIZE, WindowView};
pub use data_manager::store::{AuthStore, CallStore, ChatStore, ServerStore, UiStore};
pub use theme::{Palette, ThemePreset, VoxyTheme};
pub use screens::chat_screen::ChatsScreenState;

// Re-export selected component types used at the crate root.
pub use components::media_telemetry::TransferState;
