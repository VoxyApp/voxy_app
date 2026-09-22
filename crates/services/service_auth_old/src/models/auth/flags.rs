use lib_web::core::db::scylla::charybdis;
use lib_web::core::db::scylla::macros::charybdis_udt_model;
use lib_web::core::db::scylla::types::Int;
use lib_web::protocol::Flags;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[charybdis_udt_model(type_name = flagsudt)]
pub struct FlagsUdt {
    pub value: Int, // u16 → i32 для ScyllaDB
}

impl From<Flags> for FlagsUdt {
    fn from(f: Flags) -> Self {
        Self { value: f.0 as i32 }
    }
}

impl From<FlagsUdt> for Flags {
    fn from(f: FlagsUdt) -> Self {
        Self(f.value as u16)
    }
}
