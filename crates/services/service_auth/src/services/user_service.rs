use std::collections::HashMap;
use std::sync::Arc;

use grapple_pwd::{ContentToHash, Hasher, SchemeStatus};
use lib_auth::errors::{AuthorizeError, LoginError, NotFoundError};
use lib_protocol::bytes::Bytes;
use lib_protocol::identifiers::{IdUuid, TenantId, UserId};
use lib_protocol::{Flags, PermMask, Region, TrustLevel, uuid};
use lib_token::Attributes;
use sqlx::PgPool;

use crate::db::models::role::DbRolePerms;
use crate::db::models::user::{DbUserPassword, DbUserValidate, UserRow};
use crate::db::models::user_roles::{DbUserRole, DbUserRoleId};
use crate::db::models::{
    role::DbRole,
    user::{DbUser, DbUserLogin},
};
use crate::error::{Error, Result};

#[derive(Debug, Clone)]
pub struct ValidatedUser {
    pub id: UserId,
    pub tenant_id: TenantId,
    pub username: String,
    pub perms: PermMask,
    pub region: Region,
    pub trust_level: TrustLevel,
    pub flags: Flags,
}

pub struct UserService {
    pool: PgPool,
    pwd_hasher: Arc<Hasher>,
}

impl UserService {
    pub fn new(pool: PgPool, pwd_hasher: Arc<Hasher>) -> Self {
        Self { pool, pwd_hasher }
    }

    pub async fn validate_by_id(
        &self,
        user_id: UserId,
        tenant_id: TenantId,
        requested_perms: Option<PermMask>,
    ) -> Result<ValidatedUser> {
        let db =
            DbUserValidate::find_by_pk(&self.pool, tenant_id.as_u32() as i64, user_id.as_uuid())
                .await?
                .ok_or_else(|| Error::Auth(NotFoundError::User.into()))?;

        self.finalize(db, requested_perms).await
    }

    pub async fn add_role(
        &self,
        tenant_id: TenantId,
        user_id: UserId,
        role_id: uuid::Uuid,
        created_by: UserId,
    ) -> Result<()> {
        let row = DbUserRole {
            tenant_id: tenant_id.as_u32() as i64,
            user_id: user_id.as_uuid(),
            role_id,
            created_at: chrono::Utc::now(),
            created_by: created_by.as_uuid(),
            updated_at: None,
            updated_by: None,
        };
        DbUserRole::insert(&self.pool, row).await?;
        Ok(())
    }

    pub async fn remove_role(
        &self,
        tenant_id: TenantId,
        user_id: UserId,
        role_id: uuid::Uuid,
    ) -> Result<()> {
        DbUserRole::delete_by_pk(
            &self.pool,
            tenant_id.as_u32() as i64,
            user_id.as_uuid(),
            role_id,
        )
        .await?;
        Ok(())
    }

    pub async fn validate_by_credentials(
        &self,
        username: &str,
        password: &[u8],
        tenant_id: TenantId,
        requested_perms: Option<PermMask>,
    ) -> Result<ValidatedUser> {
        let login = DbUserLogin::find_by_username(&self.pool, tenant_id.as_u32() as i64, username)
            .await?
            .ok_or_else(|| Error::Auth(LoginError::InvalidUsername.into()))?;

        if login.is_deleted {
            return Err(Error::Auth(NotFoundError::User.into()));
        }
        if !login.is_active {
            return Err(Error::Auth(LoginError::UserDeactivated.into()));
        }

        let pwd_hash = login
            .pwd_hash
            .as_deref()
            .ok_or_else(|| Error::Auth(LoginError::PasswordNotSet.into()))?;

        let status = self
            .pwd_hasher
            .validate(
                ContentToHash {
                    content: Bytes::copy_from_slice(password),
                    salt: login.pwd_salt,
                },
                pwd_hash,
            )
            .await
            .map_err(|_| Error::Auth(LoginError::InvalidPassword.into()))?;

        if matches!(status, SchemeStatus::Outdated) {
            self.update_password(tenant_id, login.id(), password)
                .await?;
        }

        self.finalize(login, requested_perms).await
    }

    /// Hash new password + save. Uses `DbUserPassword` projection so the
    /// generated `UPDATE` touches only `pwd_hash` / `pwd_salt`, and the
    /// `WHERE` clause includes **both** `tenant_id` and `id` — mandatory in
    /// a multi-tenant schema where `id` alone is not unique.
    pub async fn update_password(
        &self,
        tenant_id: TenantId,
        user_id: UserId,
        new_password: &[u8],
    ) -> Result<()> {
        let content = ContentToHash::with_random_salt(Bytes::copy_from_slice(new_password));
        let salt = content.salt;

        let hashed = self.pwd_hasher.hash(content).await?;

        let requires_salt = self.pwd_hasher.requires_salt().unwrap_or(false);
        let pwd_salt = if requires_salt { salt } else { None };

        let row = DbUserPassword {
            tenant_id: tenant_id.as_u32() as i64,
            id: user_id.as_uuid(),
            pwd_hash: Some(hashed),
            pwd_salt,
        };

        let updated = DbUserPassword::update(&self.pool, &row).await?;
        if !updated {
            return Err(Error::Auth(NotFoundError::User.into()));
        }

        Ok(())
    }

    async fn aggregate_user_perms(&self, tenant_id: TenantId, user_id: UserId) -> Result<PermMask> {
        // 1. role_id'ы юзера
        let links = DbUserRoleId::find_all_by_user_id(
            &self.pool,
            tenant_id.as_u32() as i64,
            user_id.as_uuid(),
        )
        .await?;

        if links.is_empty() {
            return Ok(PermMask::none());
        }

        // 2. все роли тенанта в HashMap<role_id, PermMask>
        let all = DbRolePerms::find_all_in_scope(&self.pool, tenant_id.as_u32() as i64).await?;
        let map: HashMap<uuid::Uuid, PermMask> = all
            .into_iter()
            .map(|r| (r.id, PermMask::from_bytes(r.perms)))
            .collect();

        // 3. OR
        let mut mask = PermMask::none();
        for link in links {
            if let Some(perms) = map.get(&link.role_id) {
                mask = mask | *perms;
            }
        }
        Ok(mask)
    }

    async fn finalize<R: UserRow>(
        &self,
        row: R,
        requested_perms: Option<PermMask>,
    ) -> Result<ValidatedUser> {
        if row.is_deleted() {
            return Err(Error::Auth(NotFoundError::User.into()));
        }
        if !row.is_active() {
            return Err(Error::Auth(LoginError::UserDeactivated.into()));
        }

        let tenant_id = row.tenant_id();
        let perms = self.aggregate_user_perms(tenant_id, row.id()).await?;

        if let Some(req) = requested_perms {
            if !perms.has_all_mask(req) {
                return Err(Error::Auth(AuthorizeError::InsufficientPermissions.into()));
            }
        }

        Ok(ValidatedUser {
            id: row.id(),
            tenant_id,
            username: row.username().to_string(),
            perms,
            region: row.region(),
            trust_level: row.trust_level(),
            flags: row.flags(),
        })
    }
}
