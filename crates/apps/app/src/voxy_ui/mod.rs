pub(crate) mod app;
pub(crate) mod components;
pub(crate) mod data;
pub(crate) mod data_manager;
pub mod message_store;
pub(crate) mod messages;
pub(crate) mod screens;
pub(crate) mod theme;

pub use app::VoxyApp;

#[cfg(feature = "alloc-profiling")]
pub use app::bench;

pub(crate) use app::DockRenderer;
pub(crate) use components::media_telemetry::{TelemetryHealth, WaveformStyle};
pub(crate) use data::message_view::{MessageView, ViewFrame, ViewReport};
pub(crate) use data::types::{
    ActiveCallState, AppScreen, AuthState, BottomNavTab, ChatMessageItem, ChatPreview, ChatTab,
    ContactItem, ConvKey, FilePreviewState, GroupMember, InspectedUserPopup, MediaGalleryItem,
    MessageAttachment, NotificationItem, PaneContextState, PreviewMediaKind, ReactionKind,
    ReadReceipt, ScreenNavAction, SearchContext, ServerChannel, ServerChannelKind, ServerItem,
    TransferState, UploadQueueItem, UserProfile, ViewKey, VoiceParticipant,
};
pub(crate) use data_manager::DataManager;
pub(crate) use data_manager::store::{AuthStore, CallStore, ChatStore, ServerStore, UiStore};
pub(crate) use messages::{MessageWindow, WINDOW_SIZE, WindowView};
pub(crate) use screens::chat_screen::ChatsScreenState;
#[cfg(feature = "alloc-profiling")]
pub(crate) use screens::chat_screen::BenchFeedScroll;
pub(crate) use theme::{Palette, ThemePreset, VoxyTheme};
pub(crate) use voxy_dock::{
    Anchor, Component, ComponentId, ComponentRef, ComponentRegistry, ComponentType, DockConfig,
    DockEvent, DockOp, DockTree, DockWorld, DragPayload, DropError, Edge, Layout, MoveTo, SlotName,
    SpaceId, Target,
};
