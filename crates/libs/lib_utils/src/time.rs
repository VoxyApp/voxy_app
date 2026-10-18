#[cfg(not(target_arch = "wasm32"))]
pub use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(target_arch = "wasm32")]
pub use web_time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::{Duration, SystemTime, UNIX_EPOCH};

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub struct Timestamp(pub(super) SystemTime);

    impl Timestamp {
        pub fn now() -> Self {
            Self(SystemTime::now())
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

        pub fn from_secs(secs: u64) -> Self {
            Self(UNIX_EPOCH + Duration::from_secs(secs))
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::{Duration, SystemTime, UNIX_EPOCH};

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub struct Timestamp(pub(super) SystemTime);

    impl Timestamp {
        pub fn now() -> Self {
            Self(SystemTime::now())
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

        pub fn from_secs(secs: u64) -> Self {
            Self(UNIX_EPOCH + Duration::from_secs(secs))
        }
    }
}

pub use imp::Timestamp;

impl Timestamp {
    /// Секунды с Unix epoch.
    pub fn as_secs(&self) -> u64 {
        self.as_millis() / 1000
    }

    /// Секунды с Unix epoch (шорткат).
    pub fn unix_secs() -> u64 {
        Self::now().as_secs()
    }

    /// Миллисекунды с Unix epoch (шорткат).
    pub fn unix_millis() -> u64 {
        Self::now().as_millis()
    }

    /// Микросекунды с Unix epoch (шорткат).
    pub fn unix_micros() -> u64 {
        Self::now().as_micros()
    }
}
