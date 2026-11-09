use lib_sqlx::{AsDb, TryFromDb};
use serde_repr::{Deserialize_repr, Serialize_repr};

use crate::define_enum_with_values;

define_enum_with_values! {
    #[derive(Default)]
    pub enum Region {
        unknown_error: UnknownRegion
        repr: u8;

        #[default]
        Unknown = 0 => "unknown",
        Russia = 1 => "russia",
        Usa = 2 => "usa",
        Europe = 3 => "europe",
        Asia = 4 => "asia",
    }
}

#[derive(Debug)]
pub struct RegionError;

impl std::error::Error for RegionError {}
impl std::fmt::Display for RegionError {
    #[inline(always)]
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RegionError")
    }
}

impl AsDb<i16> for Region {
    #[inline(always)]
    fn as_db(self) -> i16 {
        self as i16
    }
}

impl TryFromDb<i16> for Region {
    type Error = RegionError;

    #[inline(always)]
    fn try_from_db(value: i16) -> Result<Self, Self::Error> {
        Self::try_from(value as u8).map_err(|_| RegionError)
    }
}
