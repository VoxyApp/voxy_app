use serde::{Deserialize, Serialize};

#[derive(lib_codec::MessagePack)]
#[messagepack(enum_repr = EnumRepr::NameMap)]
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[repr(u8)]
pub enum Lang {
    #[serde(rename = "en")]
    #[messagepack(rename = "en")]
    En = 0,
    #[serde(rename = "ru")]
    #[messagepack(rename = "ru")]
    Ru = 1,
    #[serde(rename = "es")]
    #[messagepack(rename = "es")]
    Es = 2,
    #[serde(rename = "de")]
    #[messagepack(rename = "de")]
    De = 3,
    #[serde(rename = "fr")]
    #[messagepack(rename = "fr")]
    Fr = 4,
}

impl Default for Lang {
    fn default() -> Self {
        Lang::En
    }
}

impl Lang {
    pub fn as_str(&self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ru => "ru",
            Lang::Es => "es",
            Lang::De => "de",
            Lang::Fr => "fr",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "ru" => Lang::Ru,
            "es" => Lang::Es,
            "de" => Lang::De,
            "fr" => Lang::Fr,
            _ => Lang::En, // по умолчанию
        }
    }
}
