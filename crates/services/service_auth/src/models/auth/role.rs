use chrono::Utc;
use lib_web::{
    core::db::scylla::{
        charybdis,
        macros::charybdis_model,
        types::{Frozen, Text, Timestamp},
    },
    protocol::{
        identifiers::{IdUuid, TenantId, UserId},
        uuid::Uuid,
        PermMask,
    },
};
use serde::{Deserialize, Serialize};

#[charybdis_model(
    table_name = roles,
    partition_keys = [title, tenant_id],
    clustering_keys = [],

    global_secondary_indexes = [],
    local_secondary_indexes = [],
)]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Role {
    /// Role name
    pub title: Text,
    pub tenant_id: Frozen<TenantId>,

    /// Role description. For what used
    pub description: Option<Text>,

    /// Allowed perms
    pub perms: Uuid,

    /// Creator id
    pub cid: UserId,
    /// Creation time
    pub ctime: Timestamp,

    /// Modifier id
    pub mid: UserId,
    /// Modifying time
    pub mtime: Timestamp,
}

impl Default for Role {
    fn default() -> Self {
        Self {
            title: "new role".into(),
            tenant_id: TenantId::SERVICE,

            description: None,
            perms: Uuid::nil(),

            cid: UserId::from_u128(0),
            ctime: Utc::now(),
            mid: UserId::from_u128(0),
            mtime: Utc::now(),
        }
    }
}

impl Role {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            ..Default::default()
        }
    }
}

partial_role!(LoginRole, title, tenant_id, perms);

impl LoginRole {
    pub fn perms_mask(&self) -> PermMask {
        PermMask(self.perms.as_u128())
    }
}
