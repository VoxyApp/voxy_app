use lib_web::core::db::scylla::macros::charybdis_udt_model;
use lib_web::core::db::scylla::{charybdis, types::SmallInt};
use lib_web::protocol::TrustLevel;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[charybdis_udt_model(type_name = trustleveludt)]
pub struct TrustLevelUdt {
    pub value: SmallInt, // 0, 50, 100, 200, 255
}

impl From<TrustLevel> for TrustLevelUdt {
    fn from(t: TrustLevel) -> Self {
        Self { value: t as i16 }
    }
}

impl From<TrustLevelUdt> for TrustLevel {
    fn from(t: TrustLevelUdt) -> Self {
        match t.value {
            0 => TrustLevel::Guest,
            50 => TrustLevel::Member,
            100 => TrustLevel::User,
            200 => TrustLevel::TenantAdmin,
            255 => TrustLevel::SuperUser,
            _ => TrustLevel::User,
        }
    }
}
