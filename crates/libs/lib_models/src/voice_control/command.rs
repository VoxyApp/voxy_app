//! Команды VoiceControl

use lib_protocol::{Identity, SourceKind};
use serde::{Deserialize, Serialize};

crate::define_service_command! {
    service: VoiceControl,

    #[derive(Debug, Clone)]
    pub enum VoiceControlCommand => pub enum VoiceControlCommandType {
        unknown_error: UnknownVoiceControlCommandType
        repr: u8;

        RegisterSource   = 0 => "register_source" : {
            local_ref: u64,
            kind: SourceKind,
            label: String
        },
        UnregisterSource = 1 => "unregister_source" : {
            local_ref: u64
        },
        Subscribe        = 2 => "subscribe" : {
            source: Identity
        },
        Unsubscribe      = 3 => "unsubscribe" : {
            source: Identity
        },
    }
}
