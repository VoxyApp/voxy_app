use chrono::Utc;
use lib_web::{
    core::db::scylla::{
        charybdis,
        macros::charybdis_model,
        types::{BigInt, Boolean, Frozen, Int, Text, Timestamp},
    },
    protocol::identifiers::{TenantId, UserId},
};
use serde::{Deserialize, Serialize};

#[charybdis_model(
    table_name = tenants,
    partition_keys = [id],
    clustering_keys = [],

    global_secondary_indexes = [subdomain, is_deleted],
    local_secondary_indexes = [],
)]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
/// Organization (tenant) in the system
pub struct Tenant {
    /// Tenant identifier (0 = platform, 1,2,3... = organizations)
    pub id: Frozen<TenantId>,

    /// Subdomain for this tenant (e.g., "acme" for acme.voxy.gg)
    pub subdomain: Text,

    /// Display name of the organization
    pub name: Text,

    /// Owner (creator) of the organization
    pub cid: UserId,

    /// Maximum number of users allowed
    pub max_users: Int,

    /// Features enabled for this tenant (bitmask)
    pub features: BigInt,

    /// Creation time
    pub ctime: Timestamp,

    /// Modify time
    pub mtime: Timestamp,

    /// Soft delete flag
    pub is_deleted: Boolean,

    /// Deleted time (if deleted)
    pub dtime: Option<Timestamp>,

    /// Identifier of deleter
    pub did: Option<UserId>,
}

#[allow(unused)]
impl Tenant {
    pub const PLATFORM_ID: i32 = 0;
    pub const PLATFORM_SUBDOMAIN: &str = "";

    pub fn is_platform(&self) -> bool {
        self.id.as_i32() == Self::PLATFORM_ID
    }

    pub fn is_deleted(&self) -> bool {
        self.is_deleted
    }

    pub fn soft_delete(&mut self, deleter: UserId) {
        self.is_deleted = true;
        self.dtime = Some(Utc::now());
        self.mtime = Utc::now();
        self.did = Some(deleter);
    }
}
