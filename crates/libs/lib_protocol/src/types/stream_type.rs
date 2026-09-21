use crate::{
    CHAT_MESSAGE_SIZE, CONTROL_MESSAGE_SIZE, FILE_MESSAGE_SIZE, NOTIFICATION_MESSAGE_SIZE,
    PRESENCE_MESSAGE_SIZE, VOICE_CONTROL_MESSAGE_SIZE,
};
use serde::{Deserialize, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};
use std::ops::{BitAnd, BitOr, BitOrAssign};

pub type MaskSize = u8;

/// Битовая маска для типов стримов
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StreamTypeMask(pub MaskSize);

impl StreamTypeMask {
    // Константы для каждого типа (степени двойки)
    pub const CONTROL: MaskSize = StreamType::Control.as_mask_byte();
    pub const CHAT: MaskSize = StreamType::Chat.as_mask_byte();
    pub const FILE: MaskSize = StreamType::File.as_mask_byte();
    pub const NOTIFICATION: MaskSize = StreamType::Notification.as_mask_byte();
    pub const PRESENCE: MaskSize = StreamType::Presence.as_mask_byte();
    pub const VOICE_CONTROL: MaskSize = StreamType::VoiceControl.as_mask_byte();

    pub const fn new() -> Self {
        Self(0)
    }

    pub fn add_type(mut self, st: StreamType) -> Self {
        self.0 |= st.as_mask_byte();
        self
    }

    pub fn contains_type(&self, st: StreamType) -> bool {
        (self.0 & st.as_mask_byte()) != 0
    }

    /// Создать из списка желаемых типов
    pub fn from_wanted(wanted: &[StreamType]) -> Self {
        let mut mask = 0;
        for &st in wanted {
            mask |= st.as_mask_byte();
        }
        Self(mask)
    }

    pub const fn from_bits(bits: u8) -> Self {
        Self(bits)
    }

    pub const fn has_control(&self) -> bool {
        (self.0 & Self::CONTROL) != 0
    }

    pub const fn has_chat(&self) -> bool {
        (self.0 & Self::CHAT) != 0
    }

    pub const fn has_file(&self) -> bool {
        (self.0 & Self::FILE) != 0
    }

    pub const fn has_notification(&self) -> bool {
        (self.0 & Self::NOTIFICATION) != 0
    }

    pub const fn has_presence(&self) -> bool {
        (self.0 & Self::PRESENCE) != 0
    }

    pub const fn has_voice_control(&self) -> bool {
        (self.0 & Self::VOICE_CONTROL) != 0
    }

    /// Получить список типов для открытия (серверная логика)
    pub fn to_stream_types(&self) -> Vec<StreamType> {
        let mut result = Vec::new();

        if self.has_control() {
            result.push(StreamType::Control);
        }

        if self.has_chat() {
            result.push(StreamType::Chat);
        }

        if self.has_file() {
            result.push(StreamType::File);
        }

        if self.has_notification() {
            result.push(StreamType::Notification);
        }

        if self.has_presence() {
            result.push(StreamType::Presence);
        }

        if self.has_voice_control() {
            result.push(StreamType::VoiceControl);
        }

        result
    }

    pub const fn intersects(&self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    pub const fn add(&mut self, mask: MaskSize) -> &mut Self {
        self.0 |= mask;
        self
    }

    pub const fn remove(&mut self, mask: MaskSize) -> &mut Self {
        self.0 &= !mask;
        self
    }

    pub const fn contains(&self, mask: MaskSize) -> bool {
        (self.0 & mask) != 0
    }

    pub const fn is_empty(&self) -> bool {
        self.0 == 0
    }

    pub fn iter(&self) -> impl Iterator<Item = StreamType> + '_ {
        let masks = [
            (Self::CONTROL, StreamType::Control),
            (Self::CHAT, StreamType::Chat),
            (Self::FILE, StreamType::File),
            (Self::NOTIFICATION, StreamType::Notification),
            (Self::PRESENCE, StreamType::Presence),
            (Self::VOICE_CONTROL, StreamType::VoiceControl),
        ];

        masks.into_iter().filter_map(
            move |(mask, st)| {
                if self.contains(mask) {
                    Some(st)
                } else {
                    None
                }
            },
        )
    }
}

impl BitOr for StreamTypeMask {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitAnd for StreamTypeMask {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl BitOrAssign for StreamTypeMask {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl Default for StreamTypeMask {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for StreamTypeMask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut first = true;
        for st in self.to_stream_types() {
            if !first {
                write!(f, "|")?;
            }
            write!(f, "{:?}", st)?;
            first = false;
        }
        if first {
            write!(f, "EMPTY")?;
        }
        Ok(())
    }
}

impl From<StreamTypeMask> for MaskSize {
    fn from(mask: StreamTypeMask) -> Self {
        mask.0
    }
}

impl From<StreamType> for StreamTypeMask {
    fn from(stream_type: StreamType) -> Self {
        stream_type.to_mask()
    }
}

impl From<Vec<StreamType>> for StreamTypeMask {
    fn from(streams: Vec<StreamType>) -> Self {
        streams
            .iter()
            .fold(Self::new(), |acc, &st| acc | st.to_mask())
    }
}

// Для сериализации как числа
impl Serialize for StreamTypeMask {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_u8(self.0 as u8)
    }
}

impl<'de> Deserialize<'de> for StreamTypeMask {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let bits = u8::deserialize(deserializer)?;
        Ok(Self(bits))
    }
}

use crate::define_enum_with_values;

define_enum_with_values! {
    /// Типы сервисов для маршрутизации
    pub enum StreamType {
        unknown_error: UnknownStreamType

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
    /// Преобразует StreamType в байты для отправки по сети
    pub fn as_mask_bytes(&self) -> [u8; 1] {
        [self.as_mask_byte()] // Chat = 1 << 1 = 2
    }

    /// Создает StreamType из байтов, полученных по сети
    pub fn from_mask_bytes(bytes: &[u8]) -> Result<Self, crate::Error> {
        match bytes.len() {
            1 => {
                let mask = bytes[0];
                // Находим индекс по маске (позиция единственного бита)
                if mask.count_ones() != 1 {
                    return Err(crate::Error::UnknownStreamType(mask));
                }
                let index = mask.trailing_zeros() as u8;
                Self::try_from(index)
            }
            other => Err(crate::Error::InvalidStreamTypeLength(
                std::mem::size_of::<MaskSize>(),
                other,
            )),
        }
    }
}

impl std::fmt::Display for StreamType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StreamType::Control => write!(
                f,
                "Control({}KB, prio:{})",
                self.buffer_size() / 1024,
                self.priority()
            ),
            StreamType::Chat => write!(
                f,
                "Chat({}KB, prio:{})",
                self.buffer_size() / 1024,
                self.priority()
            ),
            StreamType::File => write!(
                f,
                "File({}KB, prio:{})",
                self.buffer_size() / 1024,
                self.priority()
            ),
            StreamType::Notification => write!(
                f,
                "Notification({}KB, prio:{})",
                self.buffer_size() / 1024,
                self.priority()
            ),
            StreamType::Presence => write!(
                f,
                "Presence({}KB, prio:{})",
                self.buffer_size() / 1024,
                self.priority()
            ),
            StreamType::VoiceControl => write!(
                f,
                "VoiceControl({}KB, prio:{})",
                self.buffer_size() / 1024,
                self.priority()
            ),
        }
    }
}

impl From<StreamType> for MaskSize {
    fn from(st: StreamType) -> Self {
        st as MaskSize
    }
}

impl StreamType {
    pub const fn buffer_size(&self) -> usize {
        match self {
            StreamType::Control => CONTROL_MESSAGE_SIZE,
            StreamType::Chat => CHAT_MESSAGE_SIZE,
            StreamType::File => FILE_MESSAGE_SIZE,
            StreamType::Notification => NOTIFICATION_MESSAGE_SIZE,
            StreamType::Presence => PRESENCE_MESSAGE_SIZE,
            StreamType::VoiceControl => VOICE_CONTROL_MESSAGE_SIZE,
        }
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

    pub const fn as_mask_byte(self) -> u8 {
        1 << (self as MaskSize)
    }

    pub const fn to_mask(self) -> StreamTypeMask {
        StreamTypeMask(1 << (self as MaskSize))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        identifiers::{SessionId, StreamId, UserId},
        MaskSize, PermMask, StreamType, StreamTypeMask,
    };
    use bytes::Bytes;

    #[test]
    #[cfg(all(feature = "commands", feature = "events"))]
    fn test_stream_mask() {
        use crate::{
            commands::control::ControlCommand,
            events::control::{ControlEvent, ProtocolVersions},
            identifiers::IdUuid,
        };

        // Создаем маску желаемых стримов
        let mut wanted = StreamTypeMask::new();
        wanted
            .add(StreamType::Chat.as_mask_byte())
            .add(StreamType::File.as_mask_byte());

        assert!(wanted.contains(StreamType::Chat.as_mask_byte()));
        assert!(!wanted.contains(StreamType::Control.as_mask_byte()));
        assert!(wanted.has_chat());
        assert!(!wanted.has_control());

        // Проверяем конвертацию маски в список типов
        let types = wanted.to_stream_types();
        assert_eq!(types.len(), 2);
        assert!(types.contains(&StreamType::Chat));
        assert!(types.contains(&StreamType::File));

        // В команде Connect используем маску
        _ = ControlCommand::Connect {
            protocol_version: 1,
            auth_token: Bytes::from_static(b"token"),
            wanted_streams: wanted,
        };

        // В ServerHello используем конкретные типы (по одному на стрим)
        let opened_streams: Vec<(StreamType, StreamId)> = vec![
            (StreamType::Chat, StreamId(1)),
            (StreamType::File, StreamId(2)),
        ];

        let hello = ControlEvent::ServerHello {
            user_id: UserId::from_u128(1),
            session_id: SessionId::new_v4(),
            server_time: 12345,
            next_auth_update: 540,
            heartbeat_interval: 30,
            opened_streams,
            protocol_versions: ProtocolVersions {
                min: 1,
                max: 1,
                current: 1,
            },
            perm_mask: PermMask::from_bits(0xFFFF),
        };

        // Проверяем, что все открытые стримы соответствуют запрошенным
        let opened_types: Vec<StreamType> = match hello {
            ControlEvent::ServerHello { opened_streams, .. } => {
                opened_streams.into_iter().map(|(st, _)| st).collect()
            }
            _ => vec![],
        };

        for st in &[StreamType::Chat, StreamType::File] {
            assert!(opened_types.contains(st));
        }
    }

    #[test]
    fn test_mask_size() {
        assert_eq!(
            std::mem::size_of::<StreamTypeMask>(),
            std::mem::size_of::<MaskSize>()
        );
        assert_eq!(
            std::mem::size_of::<StreamType>(),
            std::mem::size_of::<MaskSize>()
        );

        // Проверка сериализации
        let mask = StreamTypeMask::from_bits(0b0010_0101);
        let bytes = rmp_serde::to_vec(&mask).unwrap();

        match std::mem::size_of::<MaskSize>() {
            1 => assert_eq!(bytes.len(), 1),
            2 => assert_eq!(bytes.len(), 2),
            _ => panic!("Unexpected size"),
        }
    }

    #[test]
    fn test_stream_type_as_bytes() {
        let st = StreamType::Chat;
        let bytes = st.as_mask_bytes();
        assert_eq!(bytes[0], 2); // Маска: 1 << 1 = 2

        let parsed = StreamType::from_mask_bytes(&bytes).unwrap();
        assert_eq!(parsed, st);
    }

    #[test]
    fn test_all_stream_types_mask_bytes() {
        let test_cases = [
            (StreamType::Control, 0b0000_0001),
            (StreamType::Chat, 0b0000_0010),
            (StreamType::File, 0b0000_0100),
            (StreamType::Notification, 0b0000_1000),
            (StreamType::Presence, 0b0001_0000),
            (StreamType::VoiceControl, 0b0010_0000),
        ];

        for (st, expected_mask) in test_cases {
            let bytes = st.as_mask_bytes();
            assert_eq!(bytes[0], expected_mask, "Failed for {:?}", st);

            let parsed = StreamType::from_mask_bytes(&bytes).unwrap();
            assert_eq!(parsed, st);
        }
    }

    #[test]
    fn test_invalid_mask_bytes() {
        // Маска с несколькими битами
        let invalid_mask = [0b0000_0011]; // Chat + Control
        assert!(StreamType::from_mask_bytes(&invalid_mask).is_err());

        // Пустой массив
        assert!(StreamType::from_mask_bytes(&[]).is_err());

        // Маска с нулевым битом
        let zero_mask = [0];
        assert!(StreamType::from_mask_bytes(&zero_mask).is_err());
    }
}
