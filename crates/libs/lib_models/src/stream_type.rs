use lib_protocol::{define_enum_with_values, envelope::ServiceKind};
use lib_transport::stream::Kind;
use serde::{Deserialize, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};

define_enum_with_values! {
    #[derive(Hash)]
    /// Типы сервисов для маршрутизации
    pub enum StreamType {
        unknown_error: UnknownStreamType
        repr: u16;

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
    /// Wire size of the discriminant (`u16`). Matches `lib_transport::stream::KIND_SIZE`.
    pub const SIZE: usize = std::mem::size_of::<Self>();

    /// Wire discriminant (`u16`) — raw value, for any non-`Kind` context.
    pub const fn as_u16(self) -> u16 {
        self as u16
    }

    /// Parse raw discriminant. Rejects values outside the known range.
    pub fn from_u16(v: u16) -> Result<Self, lib_protocol::Error> {
        Self::try_from(v)
    }

    /// Wire discriminant as `lib_transport::stream::Kind` — for `Prefix` and
    /// `QuicStreamKind::KIND`. This is the single source of truth: every
    /// `Kind` value in `stream_kinds` is derived from `StreamType` here.
    pub const fn kind(self) -> Kind {
        Kind::new(self as u16)
    }

    /// Reverse of [`kind`]: map a wire `Kind` back to a known `StreamType`.
    pub fn from_kind(k: Kind) -> Result<Self, lib_protocol::Error> {
        Self::try_from(k.raw())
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

impl PartialEq<Kind> for StreamType {
    fn eq(&self, other: &Kind) -> bool {
        self.kind().eq(other)
    }
}

impl PartialEq<StreamType> for Kind {
    fn eq(&self, other: &StreamType) -> bool {
        self.eq(&other.kind())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        chat::{self, CHAT_MESSAGE_SIZE, ChatKind},
        file::{self, FILE_MESSAGE_SIZE, FileKind},
        notification::{self, NOTIFICATION_MESSAGE_SIZE, NotificationKind},
        presence::{self, PRESENCE_MESSAGE_SIZE, PresenceKind},
        voice_control::{self, VOICE_CONTROL_MESSAGE_SIZE, VoiceControlKind},
    };
    use lib_transport::stream::StreamKind;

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
            let value = st.as_u16();
            let parsed = StreamType::from_u16(value).unwrap();
            assert_eq!(parsed, st, "roundtrip failed for {st:?}");
        }
    }

    #[test]
    fn discriminant_matches_variant() {
        assert_eq!(StreamType::Control.as_u16(), 0);
        assert_eq!(StreamType::Chat.as_u16(), 1);
        assert_eq!(StreamType::File.as_u16(), 2);
        assert_eq!(StreamType::Notification.as_u16(), 3);
        assert_eq!(StreamType::Presence.as_u16(), 4);
        assert_eq!(StreamType::VoiceControl.as_u16(), 5);
    }

    #[test]
    fn rejects_unknown_discriminant() {
        assert!(StreamType::from_u16(6).is_err());
        assert!(StreamType::from_u16(255).is_err());
        assert!(StreamType::from_u16(u16::MAX).is_err());
    }

    #[test]
    fn size_matches_wire_discriminant() {
        // #[repr(u16)] => size_of::<StreamType>() == size_of::<u16>() == 2
        assert_eq!(StreamType::SIZE, 2, "u16 discriminant");
        assert_eq!(StreamType::SIZE, std::mem::size_of::<u16>());
    }

    #[test]
    fn kind_matches_as_u16() {
        let all = [
            StreamType::Control,
            StreamType::Chat,
            StreamType::File,
            StreamType::Notification,
            StreamType::Presence,
            StreamType::VoiceControl,
        ];
        for &st in &all {
            let kind = st.kind();
            assert_eq!(kind.raw(), st.as_u16(), "kind/as_u16 mismatch for {st:?}");
            // Reverse
            assert_eq!(StreamType::from_kind(kind).unwrap(), st);
        }
    }

    #[test]
    fn from_kind_rejects_unknown() {
        use lib_transport::stream::Kind;
        assert!(StreamType::from_kind(Kind::new(6)).is_err());
        assert!(StreamType::from_kind(Kind::new(255)).is_err());
        assert!(StreamType::from_kind(Kind::new(u16::MAX)).is_err());
    }

    #[test]
    fn partial_eq_with_kind_both_ways() {
        for st in [
            StreamType::Control,
            StreamType::Chat,
            StreamType::File,
            StreamType::Notification,
            StreamType::Presence,
            StreamType::VoiceControl,
        ] {
            let k = st.kind();
            assert!(st == k, "StreamType == Kind failed for {st:?}");
            assert!(k == st, "Kind == StreamType failed for {st:?}");
        }
    }

    #[test]
    fn partial_eq_rejects_mismatch() {
        assert!(StreamType::Control != StreamType::Chat.kind());
        assert!(StreamType::Chat.kind() != StreamType::Control);
    }

    #[test]
    fn from_kind_boundary() {
        // valid
        assert_eq!(
            StreamType::from_kind(StreamType::Control.kind()).unwrap(),
            StreamType::Control,
        );
        // invalid (out of known range)
        assert!(StreamType::from_kind(lib_transport::stream::Kind::new(6)).is_err());
        assert!(StreamType::from_kind(lib_transport::stream::Kind::new(u16::MAX)).is_err());
    }

    #[test]
    fn kind_matches_stream_type() {
        assert_eq!(ChatKind::KIND, StreamType::Chat.kind());
        assert_eq!(FileKind::KIND, StreamType::File.kind());
        assert_eq!(NotificationKind::KIND, StreamType::Notification.kind());
        assert_eq!(PresenceKind::KIND, StreamType::Presence.kind());
        assert_eq!(VoiceControlKind::KIND, StreamType::VoiceControl.kind());
    }

    #[test]
    fn size_matches_constants() {
        assert_eq!(ChatKind::SIZE, CHAT_MESSAGE_SIZE);
        assert_eq!(FileKind::SIZE, FILE_MESSAGE_SIZE);
        assert_eq!(NotificationKind::SIZE, NOTIFICATION_MESSAGE_SIZE);
        assert_eq!(PresenceKind::SIZE, PRESENCE_MESSAGE_SIZE);
        assert_eq!(VoiceControlKind::SIZE, VOICE_CONTROL_MESSAGE_SIZE);
    }

    #[test]
    fn kinds_are_distinct() {
        let kinds: [Kind; 5] = [
            ChatKind::KIND,
            FileKind::KIND,
            NotificationKind::KIND,
            PresenceKind::KIND,
            VoiceControlKind::KIND,
        ];
        let unique: std::collections::HashSet<_> = kinds.iter().collect();
        assert_eq!(unique.len(), kinds.len(), "duplicate KIND discriminant");
    }

    #[test]
    fn roundtrip_via_stream_type() {
        // kind → StreamType → kind must be identity
        for (kind, ty) in [
            (ChatKind::KIND, StreamType::Chat),
            (FileKind::KIND, StreamType::File),
            (NotificationKind::KIND, StreamType::Notification),
            (PresenceKind::KIND, StreamType::Presence),
            (VoiceControlKind::KIND, StreamType::VoiceControl),
        ] {
            assert_eq!(StreamType::from_kind(kind).unwrap(), ty);
            assert_eq!(ty.kind(), kind);
        }
    }
}
