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
    pub username: String,
    pub perms: PermMask,
    pub attributes: Attributes,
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

        let row = DbUserPassword {
            tenant_id: tenant_id.as_u32() as i64,
            id: user_id.as_uuid(),
            pwd_hash: Some(hashed),
            pwd_salt: salt,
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

        let attributes = Attributes {
            tenant_id: row.tenant_id(),
            region: row.region(),
            trust_level: row.trust_level(),
            flags: row.flags(),
            _reserved: 0,
        };

        Ok(ValidatedUser {
            id: row.id(),
            username: row.username().to_string(),
            perms,
            attributes,
        })
    }
}

#[cfg(test)]
mod tests {
    use grapple_pwd::ContentToHash;
    use lib_auth::errors::{AuthorizeError, LoginError};
    use lib_protocol::{
        PermMask,
        bytes::Bytes,
        identifiers::{IdUuid, UserId},
    };

    use super::UserService;
    use crate::test_utils::*;

    // =============================================================
    // validate_by_id
    // =============================================================

    #[sqlx::test]
    async fn validate_by_id_ok(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let user = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user, 0b0011).await;

        let svc = make_user_service(pool);
        let v = svc.validate_by_id(user, tenant, None).await.unwrap();

        assert_eq!(v.id, user);
        assert_eq!(v.perms.to_bits(), 0b0011);
        assert_eq!(v.username, "alice");
    }

    #[sqlx::test]
    async fn validate_by_id_no_roles(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let user = make_user(&pool, tenant).await;

        let svc = make_user_service(pool);
        let v = svc.validate_by_id(user, tenant, None).await.unwrap();
        assert_eq!(v.perms.to_bits(), 0);
    }

    #[sqlx::test]
    async fn validate_by_id_not_found(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let svc = make_user_service(pool);

        let err = svc
            .validate_by_id(UserId::now_v7(), tenant, None)
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::NotFound(_))
        ));
    }

    #[sqlx::test]
    async fn validate_by_id_deleted(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let user = make_user_full(&pool, tenant, "alice", None, None, true, true).await;

        let svc = make_user_service(pool);
        let err = svc.validate_by_id(user, tenant, None).await.unwrap_err();
        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::NotFound(_))
        ));
    }

    #[sqlx::test]
    async fn validate_by_id_inactive(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let user = make_user_full(&pool, tenant, "alice", None, None, false, false).await;

        let svc = make_user_service(pool);
        let err = svc.validate_by_id(user, tenant, None).await.unwrap_err();
        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Login(LoginError::UserDeactivated))
        ));
    }

    #[sqlx::test]
    async fn validate_by_id_insufficient_perms(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let user = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user, 0b0001).await;

        let svc = make_user_service(pool);
        let err = svc
            .validate_by_id(user, tenant, Some(PermMask::from_bits(0b0011)))
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Authorize(
                AuthorizeError::InsufficientPermissions
            ))
        ));
    }

    #[sqlx::test]
    async fn validate_by_id_exact_match(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let user = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user, 0b0011).await;

        let svc = make_user_service(pool);
        let v = svc
            .validate_by_id(user, tenant, Some(PermMask::from_bits(0b0011)))
            .await
            .unwrap();
        assert_eq!(v.perms.to_bits(), 0b0011);
    }

    #[sqlx::test]
    async fn validate_by_id_zero_requested_ok(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let user = make_user(&pool, tenant).await;
        // никаких ролей
        let svc = make_user_service(pool);

        let v = svc
            .validate_by_id(user, tenant, Some(PermMask::none()))
            .await
            .unwrap();
        assert_eq!(v.perms.to_bits(), 0);
    }

    #[sqlx::test]
    async fn validate_by_id_unattached_role_ignored(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let user = make_user(&pool, tenant).await;
        // роль есть, но не привязана
        let _role = make_role(&pool, tenant, 0b1111).await;

        let svc = make_user_service(pool);
        let v = svc.validate_by_id(user, tenant, None).await.unwrap();
        assert_eq!(v.perms.to_bits(), 0);
    }

    // =============================================================
    // validate_by_credentials
    // =============================================================

    #[sqlx::test]
    async fn validate_by_credentials_ok(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let user = make_user_with_password(&pool, tenant, "alice", b"password1").await;
        link_role(&pool, tenant, user, 0b0011).await;

        let svc = make_user_service(pool);
        let v = svc
            .validate_by_credentials("alice", b"password1", tenant, None)
            .await
            .unwrap();

        assert_eq!(v.id, user);
        assert_eq!(v.perms.to_bits(), 0b0011);
    }

    #[sqlx::test]
    async fn validate_by_credentials_wrong_password(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        make_user_with_password(&pool, tenant, "alice", b"password1").await;

        let svc = make_user_service(pool);
        let err = svc
            .validate_by_credentials("alice", b"wrong", tenant, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Login(LoginError::InvalidPassword))
        ));
    }

    #[sqlx::test]
    async fn validate_by_credentials_unknown_user(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let svc = make_user_service(pool);

        let err = svc
            .validate_by_credentials("nobody", b"whatever", tenant, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Login(LoginError::InvalidUsername))
        ));
    }

    #[sqlx::test]
    async fn validate_by_credentials_deleted_user(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;

        let hashers = make_hashers();
        let content = ContentToHash::with_random_salt(Bytes::from_static(b"password1"));
        let salt = content.salt;
        let hash = hashers.pwd.hash(content).await.unwrap();

        make_user_full(&pool, tenant, "alice", Some(hash), salt, true, true).await;

        let svc = make_user_service(pool);
        let err = svc
            .validate_by_credentials("alice", b"password1", tenant, None)
            .await
            .unwrap_err();

        // deleted => NotFound, не палим «неверный пароль»
        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::NotFound(_))
        ));
    }

    #[sqlx::test]
    async fn validate_by_credentials_inactive_user(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;

        let hashers = make_hashers();
        let content = ContentToHash::with_random_salt(Bytes::from_static(b"password1"));
        let salt = content.salt;
        let hash = hashers.pwd.hash(content).await.unwrap();

        make_user_full(&pool, tenant, "alice", Some(hash), salt, false, false).await;

        let svc = make_user_service(pool);
        let err = svc
            .validate_by_credentials("alice", b"password1", tenant, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Login(LoginError::UserDeactivated))
        ));
    }

    #[sqlx::test]
    async fn validate_by_credentials_no_password_set(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        make_user(&pool, tenant).await;

        let svc = make_user_service(pool);
        let err = svc
            .validate_by_credentials("alice", b"whatever", tenant, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Login(LoginError::PasswordNotSet))
        ));
    }

    // =============================================================
    // roles
    // =============================================================

    #[sqlx::test]
    async fn aggregate_perms_multiple_roles(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let user = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user, 0b0001).await;
        link_role(&pool, tenant, user, 0b0100).await;

        let svc = make_user_service(pool);
        let v = svc.validate_by_id(user, tenant, None).await.unwrap();
        assert_eq!(v.perms.to_bits(), 0b0101);
    }

    #[sqlx::test]
    async fn add_and_remove_role(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let user = make_user(&pool, tenant).await;
        let role_id = make_role(&pool, tenant, 0b0011).await;

        let svc = make_user_service(pool.clone());
        let actor = UserId::nil();

        // без ролей
        assert_eq!(
            svc.validate_by_id(user, tenant, None)
                .await
                .unwrap()
                .perms
                .to_bits(),
            0
        );

        // добавили
        svc.add_role(tenant, user, role_id, actor).await.unwrap();
        assert_eq!(
            svc.validate_by_id(user, tenant, None)
                .await
                .unwrap()
                .perms
                .to_bits(),
            0b0011
        );

        // убрали
        svc.remove_role(tenant, user, role_id).await.unwrap();
        assert_eq!(
            svc.validate_by_id(user, tenant, None)
                .await
                .unwrap()
                .perms
                .to_bits(),
            0
        );
    }

    #[sqlx::test]
    async fn perms_isolated_between_tenants(pool: sqlx::PgPool) {
        let ta = make_tenant(&pool, "a").await;
        let tb = make_tenant(&pool, "b").await;

        let user_a = make_user(&pool, ta).await;
        let user_b = make_user(&pool, tb).await;

        link_role(&pool, ta, user_a, 0b0001).await;
        link_role(&pool, tb, user_b, 0b0010).await;

        let svc = make_user_service(pool);

        assert_eq!(
            svc.validate_by_id(user_a, ta, None)
                .await
                .unwrap()
                .perms
                .to_bits(),
            0b0001
        );
        assert_eq!(
            svc.validate_by_id(user_b, tb, None)
                .await
                .unwrap()
                .perms
                .to_bits(),
            0b0010
        );
    }

    // =============================================================
    // update_password
    // =============================================================

    #[sqlx::test]
    async fn update_password_then_login(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let user = make_user_with_password(&pool, tenant, "alice", b"old_password").await;

        let svc = make_user_service(pool);
        svc.update_password(tenant, user, b"new_password")
            .await
            .unwrap();

        // старый не работает
        let err = svc
            .validate_by_credentials("alice", b"old_password", tenant, None)
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Login(LoginError::InvalidPassword))
        ));

        // новый работает
        svc.validate_by_credentials("alice", b"new_password", tenant, None)
            .await
            .unwrap();
    }

    #[sqlx::test]
    async fn update_password_user_not_found(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let svc = make_user_service(pool);

        let err = svc
            .update_password(tenant, UserId::now_v7(), b"new_password")
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::NotFound(_))
        ));
    }
}
