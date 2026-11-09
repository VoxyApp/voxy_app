use serde_repr::{Deserialize_repr, Serialize_repr};

use crate::define_enum_with_values;

define_enum_with_values! {
    pub enum EventType {
        unknown_error: UnknownEventType
        repr: u8;

        Sent = 1 => "sent",
        Edited = 2 => "edited",
        Deleted = 3 => "deleted",
        Typing = 4 => "typing",
        Pinned = 5 => "pinned",
        Unpinned = 6 => "unpinned",
        Echo = 7 => "echo",
        Read = 8 => "read",
        Delivered = 9 => "delivered",
        ReactionAdded = 10 => "reaction_added",
        ReactionRemoved = 11 => "reaction_removed",
        Created = 12 => "created",
        History = 13 => "history",
        Joined = 14 => "joined",
        Left = 15 => "left",
        Muted = 16 => "muted",
        Unmuted = 17 => "unmuted",
        Deafened = 18 => "deafened",
        Undeafened = 19 => "undeafened",
        UploadStarted = 20 => "upload_started",
        UploadProgress = 21 => "upload_progress",
        UploadComplete = 22 => "upload_complete",
        DownloadStarted = 23 => "download_started",
        DownloadComplete = 24 => "download_complete",
        CursorMoved = 25 => "cursor_moved",
        SelectionChanged = 26 => "selection_changed",
        DocumentChanged = 27 => "document_changed",
        StatusUpdate = 28 => "status_update",
        Problem = 29 => "problem",
        ServerHello = 30 => "server_hello",
        AuthUpdated = 31 => "auth_updated",
        StreamOpened = 32 => "stream_opened",
        StreamClosed = 33 => "stream_closed",
        Got = 34 => "got",
    }
}
