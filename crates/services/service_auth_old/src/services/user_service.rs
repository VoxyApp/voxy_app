use std::sync::Arc;

// src/services/user_service.rs
use crate::models::auth::user::UserForLogin;
use grapple_pwd::SchemeStatus;
use lib_web::{
    auth::{
        errors::{AuthorizeError, LoginError, NotFoundError},
        token::Attributes,
    },
    core::db::ScyllaClient,
    protocol::{
        identifiers::{TenantId, UserId},
        Flags, PermMask, Region, TrustLevel,
    },
    Error, Result,
};
use tracing::debug;

#[derive(Debug)]
pub struct ValidatedUser {
    pub id: UserId,
    #[allow(unused)]
    pub username: String,
    pub perms: PermMask,
    pub is_active: bool,
    pub is_deleted: bool,
    pub tenant_id: TenantId,
    pub region: Region,
    pub flags: Flags,
    pub trust_level: TrustLevel,
}

impl ValidatedUser {
    pub fn from_user_for_login(user: UserForLogin, perms: PermMask) -> Self {
        Self {
            id: user.id,
            username: user.username,
            perms,
            tenant_id: user.tenant_id,
            is_active: user.is_active,
            is_deleted: user.is_deleted,
            region: user.region.into(),
            flags: user.flags.into(),
            trust_level: user.trust_level.into(),
        }
    }

    /// Проверяет, достаточно ли прав для запрошенных
    pub fn has_sufficient_perms(&self, requested_perms: Option<PermMask>) -> Result<()> {
        let Some(requested) = requested_perms else {
            return Ok(());
        };

        if (requested & self.perms) == requested {
            Ok(())
        } else {
            Err(Error::OAuth2(
                AuthorizeError::InsufficientPermissions.into(),
            ))
        }
    }

    /// Проверяет что пользователь активен
    pub fn ensure_active(&self) -> Result<()> {
        if !self.is_active {
            return Err(Error::OAuth2(LoginError::UserDeactivated.into()));
        }
        if self.is_deleted {
            return Err(Error::OAuth2(LoginError::UserDeleted.into()));
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct UserService {
    scylla: Arc<ScyllaClient>,
}

impl UserService {
    pub fn new(scylla: Arc<ScyllaClient>) -> Self {
        Self { scylla }
    }

    /// Validate user by ID
    pub async fn validate_by_id(
        &self,
        user_id: UserId,
        tenant_id: TenantId,
        requested_perms: Option<PermMask>,
    ) -> Result<ValidatedUser> {
        let user = UserForLogin::find_by_tenant_and_id(&self.scylla, user_id, tenant_id)
            .await?
            .ok_or_else(|| Error::OAuth2(NotFoundError::User.into()))?;

        let perms = user.get_perms_mask(&self.scylla).await?;
        let validated = ValidatedUser::from_user_for_login(user, perms);

        validated.ensure_active()?;
        validated.has_sufficient_perms(requested_perms)?;

        Ok(validated)
    }

    /// Validate user by username and password
    pub async fn validate_by_credentials(
        &self,
        username: &str,
        password: &[u8],
        tenant_id: TenantId,
        requested_perms: Option<PermMask>,
    ) -> Result<ValidatedUser> {
        let mut user = UserForLogin::find_by_tenant_and_username(&self.scylla, tenant_id, username)
            .await?
            .ok_or_else(|| Error::OAuth2(LoginError::InvalidUsername.into()))?;

        match user
            .validate_pwd(password)
            .await
            .map_err(|_| Error::OAuth2(LoginError::InvalidPassword.into()))?
        {
            SchemeStatus::Ok => {}
            SchemeStatus::Outdated => {
                user.update_password(password).await?;
                self.scylla.update(&user).await?;
                debug!("User {} updated password", username);
            }
        }

        let perms = user.get_perms_mask(&self.scylla).await?;
        let validated = ValidatedUser::from_user_for_login(user, perms);

        validated.ensure_active()?;
        validated.has_sufficient_perms(requested_perms)?;

        Ok(validated)
    }

    /// Get user attributes
    pub fn attributes_from_user(user: &ValidatedUser) -> Attributes {
        Attributes {
            tenant_id: user.tenant_id,
            region: user.region,
            trust_level: user.trust_level,
            flags: user.flags,
            _reserved: 0,
        }
    }
}
