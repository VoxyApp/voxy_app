use serde_repr::{Deserialize_repr, Serialize_repr};

use crate::define_enum_with_values;

define_enum_with_values! {
    pub enum CommandType {
        unknown_error: UnknownCommandType
        repr: u8;

        Create = 0 => "create",
        Read = 1 => "read",
        Update = 2 => "update",
        Delete = 3 => "delete",
        Send = 4 => "send",
        Edit = 5 => "edit",
        Join = 6 => "join",
        Leave = 7 => "leave",
        Upload = 8 => "upload",
        Download = 9 => "download",
        Connect = 10 => "connect",
        Disconnect = 11 => "disconnect",
        Login = 12 => "login",
        Logout = 13 => "logout",
        Refresh = 14 => "refresh",
        Register = 15 => "register",
        Pin = 16 => "pin",
        Unpin = 17 => "unpin",
        React = 18 => "react",
        Mention = 19 => "mention",
        Echo = 20 => "echo",
        MarkRead = 21 => "mark_read",
        Mute = 22 => "mute",
        Unmute = 23 => "unmute",
        Deafen = 24 => "deafen",
        Undeafen = 25 => "undeafen",
        Share = 26 => "share",
        Rename = 27 => "rename",
        Move = 28 => "move",
        StartEditing = 29 => "start_editing",
        StopEditing = 30 => "stop_editing",
        AddCursor = 31 => "add_cursor",
        RemoveCursor = 32 => "remove_cursor",
        UpdateAuth = 33 => "update_auth",
        Get = 34 => "get",
    }
}
