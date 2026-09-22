use lib_web::core::db::scylla::macros::charybdis_udt_model;
use lib_web::core::db::scylla::{charybdis, types::SmallInt};
use lib_web::protocol::Region;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[charybdis_udt_model(type_name = regionudt)]
pub struct RegionUdt {
    pub value: SmallInt,
}

impl From<Region> for RegionUdt {
    fn from(r: Region) -> Self {
        Self { value: r as i16 }
    }
}

impl From<RegionUdt> for Region {
    fn from(r: RegionUdt) -> Self {
        match r.value {
            1 => Region::Russia,
            2 => Region::Usa,
            3 => Region::Europe,
            4 => Region::Asia,
            _ => Region::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_region_conversion() {
        let r = Region::Russia;
        let udt = RegionUdt::from(r);
        assert_eq!(udt.value, 1);

        let back = Region::from(udt);
        assert_eq!(back, Region::Russia);
    }
}
