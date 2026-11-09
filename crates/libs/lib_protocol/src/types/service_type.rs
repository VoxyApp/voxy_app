use serde_repr::{Deserialize_repr, Serialize_repr};

use crate::define_enum_with_values;

define_enum_with_values! {
    /// Типы сервисов для маршрутизации
    pub enum ServiceType {
        unknown_error: UnknownService
        repr: u8;

        Gateway = 0 => "gateway",
        Chat = 1 => "chat",
        Collab = 2 => "collab",
        File = 3 => "file",
        Notification = 4 => "notification",
        Presence = 5 => "presence",
        VoiceControl = 6 => "voice_control",
    }
}

impl std::fmt::Display for ServiceType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl ServiceType {
    /// Топик для команд: `service.chat.command`
    pub const fn command_topic(&self) -> &'static str {
        match self {
            ServiceType::Gateway => "core.gateway.command",
            ServiceType::Chat => "core.chat.command",
            ServiceType::Collab => "core.collab.command",
            ServiceType::File => "core.file.command",
            ServiceType::Notification => "core.notification.command",
            ServiceType::Presence => "core.presence.command",
            ServiceType::VoiceControl => "core.voice_control.command",
        }
    }

    /// Топик для событий: `service.chat.event`
    pub const fn event_topic(&self) -> &'static str {
        match self {
            ServiceType::Gateway => "core.gateway.event",
            ServiceType::Chat => "core.chat.event",
            ServiceType::Collab => "core.collab.event",
            ServiceType::File => "core.file.event",
            ServiceType::Notification => "core.notification.event",
            ServiceType::Presence => "core.presence.event",
            ServiceType::VoiceControl => "core.voice_control.event",
        }
    }

    /// Все топики сервиса: `service.chat.*`
    pub const fn all_topics_pattern(&self) -> &'static str {
        match self {
            ServiceType::Gateway => "core.gateway.*",
            ServiceType::Chat => "core.chat.*",
            ServiceType::Collab => "core.collab.*",
            ServiceType::File => "core.file.*",
            ServiceType::Notification => "core.notification.*",
            ServiceType::Presence => "core.presence.*",
            ServiceType::VoiceControl => "core.voice_control.*",
        }
    }

    /// Топик для команд: `service.chat.command`
    pub const fn js_command_topic(&self) -> &'static str {
        match self {
            ServiceType::Gateway => "js.gateway.command",
            ServiceType::Chat => "js.chat.command",
            ServiceType::Collab => "js.collab.command",
            ServiceType::File => "js.file.command",
            ServiceType::Notification => "js.notification.command",
            ServiceType::Presence => "js.presence.command",
            ServiceType::VoiceControl => "js.voice_control.command",
        }
    }

    /// Топик для событий: `service.chat.event`
    pub const fn js_event_topic(&self) -> &'static str {
        match self {
            ServiceType::Gateway => "js.gateway.event",
            ServiceType::Chat => "js.chat.event",
            ServiceType::Collab => "js.collab.event",
            ServiceType::File => "js.file.event",
            ServiceType::Notification => "js.notification.event",
            ServiceType::Presence => "js.presence.event",
            ServiceType::VoiceControl => "js.voice_control.event",
        }
    }

    /// Все топики сервиса: `service.chat.*`
    pub const fn all_js_topics_pattern(&self) -> &'static str {
        match self {
            ServiceType::Gateway => "js.gateway.*",
            ServiceType::Chat => "js.chat.*",
            ServiceType::Collab => "js.collab.*",
            ServiceType::File => "js.file.*",
            ServiceType::Notification => "js.notification.*",
            ServiceType::Presence => "js.presence.*",
            ServiceType::VoiceControl => "js.voice_control.*",
        }
    }
}
