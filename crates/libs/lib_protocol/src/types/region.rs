use serde_repr::{Deserialize_repr, Serialize_repr};

use crate::define_enum_with_values;

define_enum_with_values! {
    #[derive(Default)]
    pub enum Region {
        unknown_error: UnknownRegion

        #[default]
        Unknown = 0 => "unknown",
        Russia = 1 => "russia",
        Usa = 2 => "usa",
        Europe = 3 => "europe",
        Asia = 4 => "asia",
    }
}
