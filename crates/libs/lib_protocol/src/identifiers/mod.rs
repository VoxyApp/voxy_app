use lib_crypto::random::{self, Random};
use lib_sqlx::{AsDb, core::FromDb};
pub use lib_utils::time::Timestamp;
use paste::paste;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

mod stream_id;

pub use stream_id::{StreamId, StreamIdError};
pub use uuid::Uuid;

// UUID v7 stores its creation time in milliseconds. The application-facing
// timestamp remains lib_utils' microsecond-precision type.
fn uuid_timestamp(timestamp: Timestamp) -> uuid::Timestamp {
    uuid::Timestamp::from_unix(
        uuid::NoContext,
        timestamp.as_secs(),
        ((timestamp.as_micros() % 1_000_000) * 1_000) as u32,
    )
}

fn app_timestamp(timestamp: uuid::Timestamp) -> Timestamp {
    let (seconds, nanos) = timestamp.to_unix();
    Timestamp::from_micros(
        seconds
            .saturating_mul(1_000_000)
            .saturating_add(u64::from(nanos) / 1_000),
    )
}

// Базовый trait для всех ID
pub trait IdUuid: Copy + fmt::Display + FromStr + Into<Uuid> {
    fn new_v4() -> Self;
    fn now_v7() -> Self;
    /// Создать UUID v7, усекая микросекунды до миллисекунд.
    /// Время UUID не заменяет server sequence/revision/cursor при clock skew.
    fn new_v7(ts: Timestamp) -> Self;
    fn nil() -> Self;
    fn as_uuid(&self) -> Uuid;
    fn from_uuid(uuid: Uuid) -> Self;
    fn from_u128(value: u128) -> Self;
    fn from_bytes(bytes: [u8; 16]) -> Self;
    /// Время UUID; для v7 точность ограничена миллисекундами.
    fn timestamp(&self) -> Option<Timestamp>;
    /// Unix timestamp (секунды, наносекунды); сохраняет прежние единицы API.
    fn to_unix_timestamp(&self) -> Option<(u64, u32)>;
    /// Получить Unix timestamp в секундах
    fn unix_seconds(&self) -> Option<i64>;
    /// Получить Unix timestamp в миллисекундах (удобно для JWT)
    fn unix_ms(&self) -> Option<i64>;
    fn is_nil(&self) -> bool;
    /// Получить ссылку на байты
    fn as_bytes(&self) -> &[u8];
    /// Получить байтовое представление (16 байт)
    fn as_bytes_exact(&self) -> [u8; 16];
}

macro_rules! id_type {
    ($name:ident, $display:expr) => {
        paste! {
            #[repr(transparent)]
            #[cfg_attr(feature = "scylla",
                charybdis::macros::charybdis_udt_model(type_name = [<$name:lower>])
            )]
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
            pub struct $name {
                value: Uuid,
            }

            impl IdUuid for $name {
                #[inline(always)]
                fn new_v4() -> Self {
                    Self {
                        value: Uuid::new_v4(),
                    }
                }

                #[inline(always)]
                fn now_v7() -> Self {
                    Self {
                        value: Uuid::now_v7(),
                    }
                }

                #[inline(always)]
                fn new_v7(ts: Timestamp) -> Self {
                    Self {
                        value: Uuid::new_v7(uuid_timestamp(ts)),
                    }
                }

                #[inline(always)]
                fn nil() -> Self {
                    Self { value: Uuid::nil() }
                }

                #[inline(always)]
                fn as_uuid(&self) -> Uuid {
                    self.value
                }

                #[inline(always)]
                fn from_bytes(bytes: [u8; 16]) -> Self {
                    Self {
                        value: Uuid::from_bytes(bytes),
                    }
                }

                #[inline(always)]
                fn from_uuid(uuid: Uuid) -> Self {
                    Self { value: uuid }
                }

                #[inline(always)]
                fn from_u128(value: u128) -> Self {
                    Self {
                        value: Uuid::from_u128(value),
                    }
                }

                #[inline(always)]
                fn timestamp(&self) -> Option<Timestamp> {
                    self.value.get_timestamp().map(app_timestamp)
                }

                /// Получить timestamp создания (для UUID v7) в формате Unix (секунды, наносекунды)
                #[inline(always)]
                fn to_unix_timestamp(&self) -> Option<(u64, u32)> {
                    self.value.get_timestamp().map(|ts| ts.to_unix())
                }

                /// Получить Unix timestamp в секундах
                fn unix_seconds(&self) -> Option<i64> {
                    self.value.get_timestamp().map(|ts| {
                        let (secs, _) = ts.to_unix();
                        secs as i64
                    })
                }

                /// Получить Unix timestamp в миллисекундах (удобно для JWT)
                fn unix_ms(&self) -> Option<i64> {
                    self.value.get_timestamp().map(|ts| {
                        let (secs, nanos) = ts.to_unix();
                        (secs * 1000 + (nanos / 1_000_000) as u64) as i64
                    })
                }

                #[inline(always)]
                fn is_nil(&self) -> bool {
                    self.value.is_nil()
                }

                /// Получить байтовое представление (16 байт)
                #[inline(always)]
                fn as_bytes_exact(&self) -> [u8; 16] {
                    *self.value.as_bytes()
                }

                /// Получить ссылку на байты
                #[inline(always)]
                fn as_bytes(&self) -> &[u8] {
                    self.value.as_bytes()
                }
            }

            // ========== КАСТОМНАЯ СЕРИАЛИЗАЦИЯ ==========
            impl Serialize for $name {
                fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
                where
                    S: Serializer,
                {
                    if serializer.is_human_readable() {
                        // Для JSON и других человеко-читаемых форматов
                        serializer.serialize_str(&self.to_string())
                    } else {
                        // Для бинарных форматов (MessagePack, etc.)
                        serializer.serialize_bytes(&self.as_bytes())
                    }
                }
            }

            impl<'de> Deserialize<'de> for $name {
                fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
                where
                    D: Deserializer<'de>,
                {
                    struct IdVisitor;

                    impl<'de> serde::de::Visitor<'de> for IdVisitor {
                        type Value = $name;

                        fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                            formatter.write_str("UUID as string or 16 bytes")
                        }

                        // Для бинарных форматов (MessagePack)
                        fn visit_bytes<E>(self, v: &[u8]) -> Result<Self::Value, E>
                        where
                            E: serde::de::Error,
                        {
                            if v.len() != 16 {
                                return Err(E::custom(format!(
                                    "UUID must be exactly 16 bytes, got {}",
                                    v.len()
                                )));
                            }
                            let mut bytes = [0u8; 16];
                            bytes.copy_from_slice(v);
                            Ok($name {
                                value: Uuid::from_bytes(bytes),
                            })
                        }

                        // Для человеко-читаемых форматов (JSON)
                        fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
                        where
                            E: serde::de::Error,
                        {
                            // Убираем префикс если есть
                            let uuid_str = if let Some(stripped) = v.strip_prefix($display) {
                                stripped
                            } else {
                                v
                            };

                            let uuid = Uuid::parse_str(uuid_str)
                                .map_err(|e| E::custom(format!("Invalid UUID: {}", e)))?;

                            Ok($name { value: uuid })
                        }
                    }

                    // Используем deserialize_any для поддержки обоих форматов
                    deserializer.deserialize_any(IdVisitor)
                }
            }
            // ========== lib_codec: UUID как bin с ровно 16 байтами ==========
            impl lib_codec::WireEncode for $name {
                #[inline]
                fn encode_wire(&self, w: &mut lib_codec::Writer) -> lib_codec::WireResult<()> {
                    w.write_bin(self.as_bytes());
                    Ok(())
                }
            }

            impl lib_codec::WireDecode for $name {
                #[inline]
                fn decode_wire(r: &mut lib_codec::Reader<'_>) -> lib_codec::WireResult<Self> {
                    let at = r.position();
                    let bin = r.read_bin_ref()?;
                    let raw: [u8; 16] = bin.try_into().map_err(|_| {
                        lib_codec::WireError::new(
                            lib_codec::WireErrorKind::LengthMismatch { expected: 16, found: bin.len() },
                            at,
                        )
                    })?;
                    Ok($name { value: Uuid::from_bytes(raw) })
                }
            }
            // =============================================

            impl fmt::Display for $name {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    write!(f, "{}{}", $display, self.value)
                }
            }

            impl AsDb<uuid::Uuid> for $name {
                #[inline(always)]
                fn as_db(self) -> uuid::Uuid {
                    self.as_uuid()
                }
            }

            impl FromDb<uuid::Uuid> for $name {
                #[inline(always)]
                fn from_db(value: uuid::Uuid) -> Self {
                    Self::from_uuid(value)
                }
            }

            impl FromStr for $name {
                type Err = uuid::Error;
                fn from_str(s: &str) -> Result<Self, Self::Err> {
                    // Убираем префикс ТОЛЬКО если он есть и это настоящий префикс
                    let uuid_str = if let Some(stripped) = s.strip_prefix($display) {
                        stripped
                    } else {
                        s
                    };
                    Ok(Self {
                        value: Uuid::parse_str(uuid_str)?,
                    })
                }
            }

            impl Default for $name {
                /// Возвращает nil UUID (все нули)
                fn default() -> Self {
                    Self::nil()
                }
            }

            impl From<Uuid> for $name {
                fn from(uuid: Uuid) -> Self {
                    Self { value: uuid }
                }
            }

            impl From<$name> for Uuid {
                fn from(id: $name) -> Self {
                    id.value
                }
            }
        }
    };
}

id_type!(UserId, "u_");
id_type!(CompanyId, "c_");
id_type!(ChannelId, "c_");
id_type!(ClientId, "c_");
id_type!(GuildId, "g_");
id_type!(MessageId, "m_");
id_type!(SessionId, "s_");
id_type!(RequestId, "r_");
id_type!(RoomId, "r_");
id_type!(RoleId, "rl_");
id_type!(AttachmentId, "a_");
id_type!(TokenId, "t_");
id_type!(ChatId, "c_");

impl TokenId {
    /// Проверить, истек ли токен (exp в секундах)
    pub fn is_expired(&self, exp_sec: i64) -> bool {
        match self.unix_seconds() {
            Some(iat_sec) => exp_sec <= iat_sec,
            None => true, // Не UUID v7 или нет timestamp
        }
    }

    /// Проверить, валиден ли токен (iat < exp)
    pub fn is_valid(&self, exp_sec: i64) -> bool {
        match self.unix_seconds() {
            Some(iat_sec) => iat_sec < exp_sec,
            None => false,
        }
    }

    /// Получить TTL в секундах
    pub fn ttl_seconds(&self, exp_sec: i64) -> Option<i64> {
        self.unix_seconds().map(|iat_sec| exp_sec - iat_sec)
    }
}

#[derive(lib_codec::MessagePack)]
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Hash)]
#[repr(transparent)]
pub struct TenantId {
    value: u32,
}

impl Random for TenantId {
    #[inline(always)]
    fn rand() -> Self {
        Self {
            value: random::random(),
        }
    }
}

impl AsDb<i64> for TenantId {
    fn as_db(self) -> i64 {
        self.as_u32() as i64
    }
}

impl FromDb<i64> for TenantId {
    #[inline(always)]
    fn from_db(value: i64) -> Self {
        TenantId::new(value as u32)
    }
}

impl TenantId {
    pub const SERVICE: Self = Self { value: 0 };
    pub const MAX: Self = Self { value: u32::MAX };

    pub const fn new(value: u32) -> Self {
        Self { value }
    }

    pub const fn is_service(&self) -> bool {
        self.value == 0
    }

    pub const fn is_organization(&self) -> bool {
        self.value > 0
    }

    pub const fn as_u32(&self) -> u32 {
        self.value
    }
}

impl From<u32> for TenantId {
    fn from(id: u32) -> Self {
        Self { value: id }
    }
}

impl From<TenantId> for u32 {
    fn from(id: TenantId) -> Self {
        id.value
    }
}

impl fmt::Debug for TenantId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TenantId({})", self.value)
    }
}

impl fmt::Display for TenantId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "t_{}", self.value)
    }
}

#[derive(lib_codec::MessagePack)]
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ConnectionId(UserId, SessionId);

impl ConnectionId {
    pub fn new(user_id: UserId) -> Self {
        Self(user_id, SessionId::now_v7())
    }

    pub const fn user_id(&self) -> UserId {
        self.0
    }

    pub const fn session_id(&self) -> SessionId {
        self.1
    }

    /// Для resume: session_id пришёл от клиента, user_id — из access_token.
    pub const fn from_parts(user_id: UserId, session_id: SessionId) -> Self {
        Self(user_id, session_id)
    }
}

impl fmt::Display for ConnectionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CID({}, {})", self.0, self.1)
    }
}

impl std::fmt::Debug for ConnectionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectionId")
            .field("user_id", &self.0)
            .field("session_id", &"<redacted>")
            .finish()
    }
}

#[derive(lib_codec::MessagePack)]
#[messagepack(transparent)]
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct KeyId(pub u8);

#[cfg(test)]
mod tests {
    use super::*;
    use rmp_serde::{from_slice, to_vec};

    #[test]
    fn v7_application_timestamp_truncates_to_milliseconds() {
        let timestamp = Timestamp::from_micros(1_700_000_000_123_456);
        let id = MessageId::new_v7(timestamp);
        assert_eq!(id.as_uuid().get_version_num(), 7);
        assert_eq!(
            id.timestamp(),
            Some(Timestamp::from_millis(1_700_000_000_123))
        );
        assert_eq!(id.to_unix_timestamp(), Some((1_700_000_000, 123_000_000)));
        assert_eq!(id.unix_ms(), Some(1_700_000_000_123));
        assert_eq!(id.unix_seconds(), Some(1_700_000_000));
    }

    #[test]
    fn v7_and_legacy_v4_preserve_wire_and_database_identity() {
        for id in [MessageId::now_v7(), MessageId::new_v4()] {
            let binary = to_vec(&id).unwrap();
            assert_eq!(&binary[..2], &[0xc4, 16]);
            assert_eq!(&binary[2..], id.as_bytes());
            assert_eq!(from_slice::<MessageId>(&binary).unwrap(), id);
            let json = serde_json::to_string(&id).unwrap();
            assert_eq!(serde_json::from_str::<MessageId>(&json).unwrap(), id);
            assert_eq!(MessageId::from_bytes(id.as_bytes_exact()), id);
            assert_eq!(MessageId::from_db(id.as_db()), id);
            assert_eq!(std::mem::size_of_val(&id), 16);
        }
        assert!(MessageId::new_v4().timestamp().is_none());
        assert!(MessageId::nil().timestamp().is_none());
    }

    #[test]
    fn test_id_creation() {
        let id = UserId::now_v7();
        assert!(!id.is_nil());

        let nil = UserId::nil();
        assert!(nil.is_nil());
    }

    #[test]
    fn test_id_conversion() {
        let id = UserId::now_v7();
        let uuid: Uuid = id.into();
        let id2 = UserId::from(uuid);
        assert_eq!(id, id2);
    }

    #[test]
    fn test_id_display() {
        let id = UserId::nil();
        let s = id.to_string();
        assert!(s.starts_with("u_"));
    }

    #[test]
    fn test_id_from_str() {
        let id = UserId::now_v7();
        let s = id.to_string();
        let parsed: UserId = s.parse().unwrap();
        assert_eq!(id, parsed);
    }

    #[test]
    fn test_id_serialization_binary() {
        let id = UserId::now_v7();

        // Сериализуем в MessagePack
        let bytes = to_vec(&id).unwrap();

        println!("MessagePack bytes: {:02x?}", bytes);

        // Проверяем что это bin8 или bin16
        assert!(
            bytes[0] == 0xc4 || bytes[0] == 0xc6,
            "Expected bin8 (0xc4) or bin16 (0xc6), got 0x{:02x}",
            bytes[0]
        );

        // Проверяем длину
        if bytes[0] == 0xc4 {
            assert_eq!(bytes[1], 16, "Expected length 16, got {}", bytes[1]);
            assert_eq!(bytes.len(), 1 + 1 + 16);
        } else {
            let len = u16::from_be_bytes([bytes[1], bytes[2]]);
            assert_eq!(len, 16, "Expected length 16, got {}", len);
            assert_eq!(bytes.len(), 1 + 2 + 16);
        }

        // Десериализуем обратно
        let deserialized: UserId = from_slice(&bytes).unwrap();
        assert_eq!(id, deserialized);
    }

    #[test]
    fn test_id_serialization_json() {
        let id = UserId::now_v7();

        // Сериализуем в JSON
        let json = serde_json::to_string(&id).unwrap();
        println!("JSON: {}", json);

        // JSON должен содержать строку с префиксом в кавычках
        let expected = format!("\"u_{}\"", id.as_uuid());
        assert_eq!(json, expected);

        // Десериализуем обратно
        let deserialized: UserId = serde_json::from_str(&json).unwrap();
        assert_eq!(id, deserialized);
    }

    #[test]
    fn test_id_json_roundtrip_without_prefix() {
        let id = UserId::now_v7();
        let uuid_str = id.as_uuid().to_string();

        // JSON без префикса (чистый UUID)
        let json = format!("\"{}\"", uuid_str);
        let deserialized: UserId = serde_json::from_str(&json).unwrap();

        // Должен десериализоваться правильно
        assert_eq!(deserialized.as_uuid(), id.as_uuid());
    }

    #[test]
    fn test_id_size() {
        assert_eq!(std::mem::size_of::<UserId>(), 16);
        assert_eq!(std::mem::align_of::<UserId>(), std::mem::align_of::<Uuid>());
    }

    #[test]
    fn test_id_comparison() {
        let id1 = UserId::new_v4();
        let id2 = UserId::new_v4();
        assert_ne!(id1, id2);
        assert_eq!(id1, id1);
    }
}
