#[cfg(not(target_arch = "wasm32"))]
pub use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(target_arch = "wasm32")]
pub use web_time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ============================================================
// Timestamp
// ============================================================

/// Момент времени с Unix epoch.
///
/// Хранится с точностью до **микросекунд** — это wire-единица для `Envelope::timestamp`.
/// `now()` сразу усекает наносекунды до микросекунд, чтобы `Eq` между
/// оригиналом и roundtrip-результатом через serialize/deserialize был стабильным.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Timestamp(pub(super) SystemTime);

impl Timestamp {
    /// Текущий момент, усечённый до микросекунд.
    pub fn now() -> Self {
        let micros = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_micros() as u64;
        Self(UNIX_EPOCH + Duration::from_micros(micros))
    }

    pub fn unix_epoch() -> Self {
        Self(UNIX_EPOCH)
    }

    pub fn duration_since(&self, earlier: Timestamp) -> Duration {
        self.0.duration_since(earlier.0).unwrap_or_default()
    }

    pub fn as_millis(&self) -> u64 {
        self.duration_since(Self::unix_epoch()).as_millis() as u64
    }

    pub fn as_micros(&self) -> u64 {
        self.duration_since(Self::unix_epoch()).as_micros() as u64
    }

    pub fn as_secs(&self) -> u64 {
        self.as_millis() / 1000
    }

    pub fn from_secs(secs: u64) -> Self {
        Self(UNIX_EPOCH + Duration::from_secs(secs))
    }

    pub fn from_millis(millis: u64) -> Self {
        Self(UNIX_EPOCH + Duration::from_millis(millis))
    }

    pub fn from_micros(micros: u64) -> Self {
        Self(UNIX_EPOCH + Duration::from_micros(micros))
    }

    /// `i64`-микросекунды — wire-представление для `Envelope::timestamp`.
    pub fn as_micros_i64(&self) -> i64 {
        self.as_micros() as i64
    }

    /// `true`, если момент раньше Unix epoch (валидация входящих пакетов).
    pub fn is_before_epoch(&self) -> bool {
        self.0 < UNIX_EPOCH
    }

    /// Возраст относительно текущего момента.
    pub fn age(&self) -> Duration {
        Self::now().duration_since(*self)
    }

    // Шорткаты
    pub fn unix_secs() -> u64 {
        Self::now().as_secs()
    }

    pub fn unix_millis() -> u64 {
        Self::now().as_millis()
    }

    pub fn unix_micros() -> u64 {
        Self::now().as_micros()
    }
}

impl std::fmt::Display for Timestamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{:06}", self.as_secs(), self.as_micros() % 1_000_000)
    }
}

// ============================================================
// Serialize / Deserialize (wire = i64 микросекунды)
// ============================================================

#[cfg(feature = "serde")]
mod serde_impl {
    use super::Timestamp;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    impl Serialize for Timestamp {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            // i64, не u64 — иначе msgpack-тег меняется (0xcf vs 0xd3).
            s.serialize_i64(self.as_micros_i64())
        }
    }

    impl<'de> Deserialize<'de> for Timestamp {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            let micros = i64::deserialize(d)?;
            if micros < 0 {
                return Err(serde::de::Error::custom(format!(
                    "negative timestamp: {micros}"
                )));
            }
            Ok(Timestamp::from_micros(micros as u64))
        }
    }
}

// ============================================================
// Тесты
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;
    use lib_macros::target_test;

    #[target_test]
    fn now_is_microsecond_canonical() {
        let ts = Timestamp::now();
        let roundtrip = Timestamp::from_micros(ts.as_micros());
        assert_eq!(ts, roundtrip);
    }

    #[target_test]
    #[cfg(feature = "serde")]
    fn serde_roundtrip_preserves_timestamp() {
        let ts = Timestamp::now();
        let micros = ts.as_micros_i64();

        let bytes = rmp_serde::to_vec(&ts).unwrap();
        let decoded: Timestamp = rmp_serde::from_slice(&bytes).unwrap();

        assert_eq!(ts, decoded);
        assert_eq!(decoded.as_micros_i64(), micros);
    }

    #[target_test]
    fn from_micros_roundtrip() {
        for micros in [0u64, 1, 1_000, 1_000_000, 1_700_000_000_000_000] {
            let ts = Timestamp::from_micros(micros);
            assert_eq!(ts.as_micros(), micros);
        }
    }

    #[target_test]
    fn from_secs_and_millis() {
        assert_eq!(Timestamp::from_secs(1).as_micros(), 1_000_000);
        assert_eq!(Timestamp::from_millis(1).as_micros(), 1_000);
    }

    #[target_test]
    fn display_format() {
        let ts = Timestamp::from_micros(1_700_000_000_123_456);
        assert_eq!(ts.to_string(), "1700000000.123456");
    }

    #[target_test]
    fn is_before_epoch() {
        assert!(!Timestamp::unix_epoch().is_before_epoch());
        assert!(!Timestamp::from_micros(1).is_before_epoch());
    }
}
