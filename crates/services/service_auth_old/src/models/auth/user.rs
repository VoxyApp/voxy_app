use chrono::Utc;
use grapple_pwd::{ContentToHash, Hasher, SchemeStatus};
use lib_web::auth::errors::LoginError;
use lib_web::core::db::scylla::query::CharybdisQuery;
use lib_web::core::db::scylla::types::Frozen;
use lib_web::core::db::ScyllaClient;
use lib_web::protocol::bytes::Bytes;
use lib_web::protocol::identifiers::{IdUuid, TenantId};
use lib_web::protocol::{Flags, PermMask, Region, TrustLevel};
use lib_web::{
    core::db::scylla::{
        charybdis,
        macros::charybdis_model,
        types::{Boolean, Set, Text, Timestamp, Uuid},
    },
    protocol::identifiers::UserId,
};
use lib_web::{Error, Result};
use std::collections::HashSet;
use std::sync::OnceLock;

use crate::models::auth::flags::FlagsUdt;
use crate::models::auth::region::RegionUdt;
use crate::models::auth::trust_level::TrustLevelUdt;
use crate::{models::auth::role::LoginRole, service_config};

static HASHER: OnceLock<Hasher> = OnceLock::new();

fn get_hasher() -> &'static Hasher {
    HASHER.get_or_init(|| Hasher::new(&service_config().PWD_HASH_SCHEME, "pwd"))
}

#[charybdis_model(
    table_name = users,
    partition_keys = [tenant_id],
    clustering_keys = [username],

    global_secondary_indexes = [id],
    local_secondary_indexes = [],
)]
#[derive(Debug, Clone)]
pub struct User {
    /// Unique User Identificator
    pub id: Frozen<UserId>,
    pub tenant_id: Frozen<TenantId>,

    /// Is user allowed to authorize
    pub is_active: Boolean,
    /// Is user deleted
    pub is_deleted: Boolean,

    /// Username
    pub username: Text,
    /// Emails
    pub emails: Set<Text>,

    pub region: RegionUdt,
    pub trust_level: TrustLevelUdt,
    pub flags: FlagsUdt,

    /// Roles of the user
    pub roles: Set<Text>,

    /// Password hash in format `#scheme#hash`
    pub pwd_hash: Option<Text>,
    /// Password salt. Optional, since salt could contains in `pwd_hash`
    pub pwd_salt: Option<Uuid>,

    /// Creator id
    pub cid: UserId,
    /// Creation time
    pub ctime: Timestamp,

    /// Modifier id
    pub mid: UserId,
    /// Modifying time
    pub mtime: Timestamp,

    /// Deteter id
    pub did: Option<UserId>,
    /// Deleting time
    pub dtime: Option<Timestamp>,
}

impl Default for User {
    fn default() -> Self {
        Self {
            id: UserId::new_v4(),
            username: "new user".into(),
            is_active: true,
            is_deleted: false,
            emails: HashSet::new(),
            roles: HashSet::new(),
            pwd_hash: None,
            pwd_salt: None,
            tenant_id: TenantId::SERVICE,

            region: RegionUdt::from(Region::Russia),
            trust_level: TrustLevelUdt::from(TrustLevel::User),
            flags: FlagsUdt::from(Flags::default()),

            cid: UserId::from_u128(0),
            ctime: Utc::now(),
            mid: UserId::from_u128(0),
            mtime: Utc::now(),
            did: None,
            dtime: None,
        }
    }
}

partial_user!(
    UserForLogin,
    tenant_id,
    username,
    id,
    is_active,
    is_deleted,
    roles,
    pwd_hash,
    pwd_salt,
    region,
    trust_level,
    flags
);

impl UserForLogin {
    pub fn new(username: impl Into<String>, tenant_id: TenantId) -> Self {
        Self {
            id: UserId::new_v4(),
            username: username.into(),
            pwd_hash: None,
            pwd_salt: None,
            roles: HashSet::new(),

            region: RegionUdt::from(Region::Russia),
            trust_level: TrustLevelUdt::from(TrustLevel::User),
            flags: FlagsUdt::from(Flags::default()),

            tenant_id,
            is_active: true,
            is_deleted: false,
        }
    }

    pub async fn update_password(&mut self, password: &[u8]) -> Result<()> {
        let pwd_to_hash = ContentToHash::with_random_salt(Bytes::copy_from_slice(password));
        let salt = pwd_to_hash.salt;
        let hasher = get_hasher();
        let pwd_hashed = hasher.hash(pwd_to_hash).await?;

        _ = self.pwd_hash.insert(pwd_hashed);

        if hasher.requires_salt()? {
            self.pwd_salt = salt;
        } else {
            self.pwd_salt = None;
        }

        Ok(())
    }

    pub async fn validate_pwd(&mut self, pwd: &[u8]) -> Result<SchemeStatus> {
        let pwd_hash = self
            .pwd_hash
            .as_ref()
            .ok_or_else(|| Error::OAuth2(LoginError::PasswordNotSet.into()))?;

        let to_hash = ContentToHash {
            content: Bytes::copy_from_slice(pwd),
            salt: self.pwd_salt,
        };

        let hasher = get_hasher();
        Ok(hasher.validate(to_hash, pwd_hash).await?)
    }

    pub async fn find_by_tenant_and_id(
        scylla: &ScyllaClient,
        user_id: UserId,
        tenant_id: TenantId,
    ) -> Result<Option<Self>> {
        let values = (tenant_id, user_id);

        let query = CharybdisQuery::new(
            "SELECT tenant_id, username, id, is_active, is_deleted, roles, pwd_hash, pwd_salt, region, trust_level, flags FROM users WHERE tenant_id = ? AND id = ? LIMIT 1",
            charybdis::query::QueryValue::Owned(values),
        );

        let user = scylla.get_optional(query).await?;

        Ok(user)
    }

    pub async fn find_by_tenant_and_username(
        scylla: &ScyllaClient,
        tenant_id: TenantId,
        username: &str,
    ) -> Result<Option<Self>> {
        let values = (tenant_id, username);

        let query = CharybdisQuery::new(
            "SELECT tenant_id, username, id, is_active, is_deleted, roles, pwd_hash, pwd_salt, region, trust_level, flags FROM users WHERE tenant_id = ? AND username = ? LIMIT 1",
            charybdis::query::QueryValue::Owned(values),
        );

        let user = scylla.get_optional(query).await?;

        Ok(user)
    }

    pub fn get_role_queries(
        &self,
    ) -> Vec<
        charybdis::query::CharybdisQuery<
            '_,
            (String, TenantId),
            LoginRole,
            charybdis::query::ModelRow,
        >,
    > {
        self.roles
            .iter()
            .map(|role| LoginRole::find_by_title_and_tenant_id(role.to_owned(), self.tenant_id))
            .collect()
    }

    pub async fn get_roles(&self, scylla: &ScyllaClient) -> Result<Vec<LoginRole>> {
        if self.roles.is_empty() {
            return Ok(Vec::new());
        }

        let queries = self.get_role_queries();

        Ok(scylla.get_many(queries).await?)
    }

    pub async fn get_perms_mask(&self, scylla: &ScyllaClient) -> Result<PermMask> {
        let roles = self.get_roles(scylla).await?;

        let mut mask = PermMask::none();
        for role in roles {
            mask = mask | role.perms_mask();
        }

        Ok(mask)
    }
}
