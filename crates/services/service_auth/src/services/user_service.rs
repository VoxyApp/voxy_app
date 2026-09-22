//! User service — orchestrates user validation, password hashing,
//! and perms aggregation.

use std::sync::Arc;

use crate::db::repos::{RoleRepo, UserRepo};
use crate::domain::User;
use crate::error::{Error, Result};
use grapple_pwd::{ContentToHash, Hasher, SchemeStatus};
use lib_auth::errors::{AuthorizeError, LoginError, NotFoundError};
use lib_protocol::bytes::Bytes;
use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{TenantId, UserId},
};
use lib_token::Attributes;
use sqlx::PgPool;

/// A user that passed all checks:
///   - exists in DB
///   - is_active + not is_deleted
///   - password verified (for credential login)
///   - has all requested perms (if requested_perms was Some)
///
/// Only `UserService` can construct it.
#[derive(Debug, Clone)]
pub struct ValidatedUser {
    pub id: UserId,
    pub tenant_id: TenantId,
    pub username: String,
    pub emails: Vec<String>,
    pub roles: Vec<String>,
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

    /// Validate user by ID (for refresh / session validation).
    ///
    /// Does not check password — only existence, active flag, and perms.
    pub async fn validate_by_id(
        &self,
        user_id: UserId,
        tenant_id: TenantId,
        requested_perms: Option<PermMask>,
    ) -> Result<ValidatedUser> {
        let user = UserRepo::find_by_id_and_tenant(&self.pool, user_id, tenant_id)
            .await?
            .ok_or_else(|| Error::Auth(NotFoundError::User.into()))?;

        self.finish_validation(user, requested_perms).await
    }

    /// Validate user by username + password (login flow).
    pub async fn validate_by_credentials(
        &self,
        username: &str,
        password: &[u8],
        tenant_id: TenantId,
        requested_perms: Option<PermMask>,
    ) -> Result<ValidatedUser> {
        let user = UserRepo::find_by_username(&self.pool, tenant_id, username)
            .await?
            .ok_or_else(|| Error::Auth(LoginError::InvalidUsername.into()))?;

        // Early exit: deleted users → NotFoundError::User (не «неверный пароль»)
        if user.is_deleted {
            return Err(Error::Auth(NotFoundError::User.into()));
        }
        if !user.is_active {
            return Err(Error::Auth(LoginError::UserDeactivated.into()));
        }

        // Password must be set — otherwise user cannot use password login
        let pwd_hash = user
            .pwd_hash
            .as_deref()
            .ok_or_else(|| Error::Auth(LoginError::PasswordNotSet.into()))?
            .to_string();

        let status = self
            .pwd_hasher
            .validate(
                ContentToHash {
                    content: Bytes::copy_from_slice(password),
                    salt: user.pwd_salt, // None for argon2id
                },
                &pwd_hash,
            )
            .await
            .map_err(|_| Error::Auth(LoginError::InvalidPassword.into()))?;

        // Old scheme → rehash & save
        if matches!(status, SchemeStatus::Outdated) {
            self.update_password(user.id, password).await?;
        }

        self.finish_validation(user, requested_perms).await
    }

    /// Hash new password + save to DB.
    ///
    /// For argon2id, `pwd_salt` is stored as `None` — salt is embedded in the hash.
    pub async fn update_password(&self, user_id: UserId, new_password: &[u8]) -> Result<()> {
        let content = ContentToHash::with_random_salt(Bytes::copy_from_slice(new_password));
        let salt = content.salt;

        let hashed = self.pwd_hasher.hash(content).await?;

        let requires_salt = self.pwd_hasher.requires_salt().unwrap_or(false);
        let pwd_salt = if requires_salt { salt } else { None };

        UserRepo::update_password(&self.pool, user_id, &hashed, pwd_salt).await?;
        Ok(())
    }

    /// Aggregate permissions from all of the user's roles.
    pub async fn aggregate_perms(&self, user: &User) -> Result<PermMask> {
        if user.roles.is_empty() {
            return Ok(PermMask::none());
        }

        let roles = RoleRepo::find_by_titles(&self.pool, user.tenant_id, &user.roles).await?;

        let mut mask = PermMask::none();
        for role in roles {
            mask = mask | role.perms;
        }
        Ok(mask)
    }

    /// Convert a validated user into token attributes.
    pub fn attributes_from_user(user: &ValidatedUser) -> Attributes {
        Attributes {
            tenant_id: user.tenant_id,
            region: user.region,
            trust_level: user.trust_level,
            flags: user.flags,
            _reserved: 0,
        }
    }

    // ---------------------------------------------------------------
    // Internal helpers
    // ---------------------------------------------------------------

    /// Common tail of `validate_by_*`: aggregate perms and check sufficiency.
    async fn finish_validation(
        &self,
        user: User,
        requested_perms: Option<PermMask>,
    ) -> Result<ValidatedUser> {
        if user.is_deleted {
            return Err(Error::Auth(NotFoundError::User.into()));
        }
        if !user.is_active {
            return Err(Error::Auth(LoginError::UserDeactivated.into()));
        }

        let perms = self.aggregate_perms(&user).await?;

        if let Some(req) = requested_perms {
            if !perms.has_all_mask(req) {
                return Err(Error::Auth(AuthorizeError::InsufficientPermissions.into()));
            }
        }

        Ok(ValidatedUser {
            id: user.id,
            tenant_id: user.tenant_id,
            username: user.username,
            emails: user.emails,
            roles: user.roles,
            perms,
            region: user.region,
            trust_level: user.trust_level,
            flags: user.flags,
        })
    }
}

#[cfg(test)]
mod tests {
    use lib_protocol::identifiers::IdUuid;

    use super::*;

    #[test]
    fn attributes_from_user_works() {
        let user = ValidatedUser {
            id: UserId::now_v7(),
            tenant_id: TenantId::new(42),
            username: "alice".into(),
            emails: vec![],
            roles: vec![],
            perms: PermMask::none(),
            region: Region::Russia,
            trust_level: TrustLevel::User,
            flags: Flags::EMAIL_VERIFIED,
        };

        let attrs = UserService::attributes_from_user(&user);
        assert_eq!(attrs.tenant_id, TenantId::new(42));
        assert_eq!(attrs.region, Region::Russia);
        assert_eq!(attrs.trust_level, TrustLevel::User);
        assert_eq!(attrs.flags, Flags::EMAIL_VERIFIED);
    }
}
