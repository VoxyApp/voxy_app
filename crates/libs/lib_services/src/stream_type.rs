use lib_protocol::define_enum_with_values;
use serde::{Deserialize, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};

define_enum_with_values! {
    #[derive(Hash)]
    /// Типы сервисов для маршрутизации
    pub enum StreamType {
        unknown_error: UnknownStreamType
        repr: u8;

        /// 4KB - Управление соединением (аутентификация, heartbeat)
        Control = 0 => "control",
        /// 8KB - Сообщения чата
        Chat = 1 => "chat",
        /// 64KB - Файлы (большие данные)
        File = 2 => "file",
        /// 4KB - Уведомления
        Notification = 3 => "notification",
        /// 4KB - Статусы пользователей
        Presence = 4 => "presence",
        /// 1KB - Контроль голосового канала
        VoiceControl = 5 => "voice_control",
    }
}

impl StreamType {
    pub const SIZE: usize = std::mem::size_of::<Self>();

    /// Wire discriminant (u8) for `Prefix::encode`.
    pub const fn as_byte(self) -> u8 {
        self as u8
    }

    /// Parse wire discriminant. Rejects values outside the known range.
    pub fn from_byte(b: u8) -> Result<Self, lib_protocol::Error> {
        Self::try_from(b)
    }

    pub const fn priority(&self) -> i32 {
        match self {
            StreamType::Control => 0,      // Сверхвысокий
            StreamType::VoiceControl => 1, // Высокий
            StreamType::Chat => 2,         // Средний
            StreamType::Notification => 2, // Средний
            StreamType::Presence => 3,     // Низкий
            StreamType::File => 4,         // Самый низкий
        }
    }
}

impl std::fmt::Display for StreamType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}(prio:{})", self, self.priority())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_every_stream_type() {
        let all = [
            StreamType::Control,
            StreamType::Chat,
            StreamType::File,
            StreamType::Notification,
            StreamType::Presence,
            StreamType::VoiceControl,
        ];
        for &st in &all {
            let byte = st.as_byte();
            let parsed = StreamType::from_byte(byte).unwrap();
            assert_eq!(parsed, st, "roundtrip failed for {st:?}");
        }
    }

    #[test]
    fn discriminant_matches_variant() {
        assert_eq!(StreamType::Control.as_byte(), 0);
        assert_eq!(StreamType::Chat.as_byte(), 1);
        assert_eq!(StreamType::File.as_byte(), 2);
        assert_eq!(StreamType::Notification.as_byte(), 3);
        assert_eq!(StreamType::Presence.as_byte(), 4);
        assert_eq!(StreamType::VoiceControl.as_byte(), 5);
    }

    #[test]
    fn rejects_unknown_discriminant() {
        assert!(StreamType::from_byte(6).is_err());
        assert!(StreamType::from_byte(255).is_err());
    }
}
