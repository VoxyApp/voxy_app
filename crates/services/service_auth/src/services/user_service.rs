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
    // =============================================================
    // Helpers
    // =============================================================

    use chrono::Utc;
    use lib_protocol::{
        PermMask, Region, TrustLevel,
        identifiers::{IdUuid, TenantId, UserId},
        uuid,
    };
    use sqlx::PgPool;

    use crate::{
        db::models::{role::DbRole, tenant::DbTenant, user::DbUser, user_roles::DbUserRole},
        services::UserService,
        state::Hashers,
    };

    async fn make_tenant(pool: &PgPool, subdomain: &str) -> TenantId {
        let id = DbTenant::insert(
            pool,
            DbTenant {
                id: 0,
                subdomain: subdomain.into(),
                name: subdomain.into(),
                owner_id: None,
                is_deleted: false,
                created_at: Utc::now(),
                updated_at: None,
            },
        )
        .await
        .unwrap();
        TenantId::new(id as u32)
    }

    async fn make_role(pool: &PgPool, tenant_id: TenantId, title: &str, perms: u128) -> uuid::Uuid {
        DbRole::insert(
            pool,
            DbRole {
                tenant_id: tenant_id.as_u32() as i64,
                id: uuid::Uuid::nil(),
                title: title.into(),
                description: None,
                perms: perms.to_le_bytes(),
                created_at: Utc::now(),
                created_by: uuid::Uuid::nil(),
                updated_at: None,
                updated_by: None,
            },
        )
        .await
        .unwrap()
    }

    async fn make_user(
        pool: &PgPool,
        tenant_id: TenantId,
        username: &str,
        pwd_hash: Option<String>,
        pwd_salt: Option<uuid::Uuid>,
        is_active: bool,
        is_deleted: bool,
    ) -> UserId {
        let id = DbUser::insert(
            pool,
            DbUser {
                tenant_id: tenant_id.as_u32() as i64,
                id: uuid::Uuid::nil(),
                username: username.into(),
                emails: vec![],
                region: Region::Europe as i16,
                trust_level: TrustLevel::User as i16,
                flags: 0,
                is_active,
                is_deleted,
                pwd_hash,
                pwd_salt,
                created_at: Utc::now(),
                updated_at: None,
                deleted_at: None,
                deleted_by: None,
            },
        )
        .await
        .unwrap();
        UserId::from_uuid(id)
    }

    async fn link_role(pool: &PgPool, tenant_id: TenantId, user_id: UserId, role_id: uuid::Uuid) {
        DbUserRole::insert(
            pool,
            DbUserRole {
                tenant_id: tenant_id.as_u32() as i64,
                user_id: user_id.as_uuid(),
                role_id,
                created_at: Utc::now(),
                created_by: uuid::Uuid::nil(),
                updated_at: None,
                updated_by: None,
            },
        )
        .await
        .unwrap();
    }

    fn make_service(pool: PgPool) -> UserService {
        let hashers = Hashers::from_config().unwrap();
        UserService::new(pool, hashers.pwd)
    }

    // =============================================================
    // validate_by_id
    // =============================================================

    #[sqlx::test]
    async fn validate_by_id_ok(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let role = make_role(&pool, tenant, "user", 0b0011).await;
        let user = make_user(&pool, tenant, "alice", None, None, true, false).await;
        link_role(&pool, tenant, user, role).await;

        let svc = make_service(pool);
        let validated = svc.validate_by_id(user, tenant, None).await.unwrap();

        assert_eq!(validated.id, user);
        assert_eq!(validated.perms.to_bits(), 0b0011);
        assert_eq!(validated.username, "alice");
    }

    #[sqlx::test]
    async fn validate_by_id_not_found(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let svc = make_service(pool);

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
    async fn validate_by_id_deleted(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let user = make_user(&pool, tenant, "alice", None, None, true, true).await;
        let svc = make_service(pool);

        let err = svc.validate_by_id(user, tenant, None).await.unwrap_err();
        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::NotFound(_))
        ));
    }

    #[sqlx::test]
    async fn validate_by_id_inactive(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let user = make_user(&pool, tenant, "alice", None, None, false, false).await;
        let svc = make_service(pool);

        let err = svc.validate_by_id(user, tenant, None).await.unwrap_err();
        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Login(
                lib_auth::errors::LoginError::UserDeactivated
            ))
        ));
    }

    #[sqlx::test]
    async fn validate_by_id_insufficient_perms(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let role = make_role(&pool, tenant, "user", 0b0001).await;
        let user = make_user(&pool, tenant, "alice", None, None, true, false).await;
        link_role(&pool, tenant, user, role).await;

        let svc = make_service(pool);
        let requested = PermMask::from_bits(0b0011); // требует больше

        let err = svc
            .validate_by_id(user, tenant, Some(requested))
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Authorize(
                lib_auth::errors::AuthorizeError::InsufficientPermissions
            ))
        ));
    }

    // =============================================================
    // validate_by_credentials
    // =============================================================

    #[sqlx::test]
    async fn validate_by_credentials_ok(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let role = make_role(&pool, tenant, "user", 0b0011).await;

        // Хешируем пароль через Hashers
        let hashers = Hashers::from_config().unwrap();
        let content = grapple_pwd::ContentToHash::with_random_salt(
            lib_protocol::bytes::Bytes::from_static(b"password1"),
        );
        let salt = content.salt;
        let hash = hashers.pwd.hash(content).await.unwrap();

        let user = make_user(&pool, tenant, "alice", Some(hash), salt, true, false).await;
        link_role(&pool, tenant, user, role).await;

        let svc = UserService::new(pool, hashers.pwd);
        let validated = svc
            .validate_by_credentials("alice", b"password1", tenant, None)
            .await
            .unwrap();

        assert_eq!(validated.id, user);
        assert_eq!(validated.perms.to_bits(), 0b0011);
    }

    #[sqlx::test]
    async fn validate_by_credentials_wrong_password(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let hashers = Hashers::from_config().unwrap();
        let content = grapple_pwd::ContentToHash::with_random_salt(
            lib_protocol::bytes::Bytes::from_static(b"password1"),
        );
        let salt = content.salt;
        let hash = hashers.pwd.hash(content).await.unwrap();

        make_user(&pool, tenant, "alice", Some(hash), salt, true, false).await;

        let svc = UserService::new(pool, hashers.pwd);
        let err = svc
            .validate_by_credentials("alice", b"wrong", tenant, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Login(
                lib_auth::errors::LoginError::InvalidPassword
            ))
        ));
    }

    #[sqlx::test]
    async fn validate_by_credentials_unknown_user(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let svc = make_service(pool);

        let err = svc
            .validate_by_credentials("nobody", b"whatever", tenant, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Login(
                lib_auth::errors::LoginError::InvalidUsername
            ))
        ));
    }

    #[sqlx::test]
    async fn validate_by_credentials_deleted_user(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let hashers = Hashers::from_config().unwrap();
        let content = grapple_pwd::ContentToHash::with_random_salt(
            lib_protocol::bytes::Bytes::from_static(b"password1"),
        );
        let salt = content.salt;
        let hash = hashers.pwd.hash(content).await.unwrap();

        make_user(&pool, tenant, "alice", Some(hash), salt, true, true).await;

        let svc = UserService::new(pool, hashers.pwd);
        let err = svc
            .validate_by_credentials("alice", b"password1", tenant, None)
            .await
            .unwrap_err();

        // Удалённый не палит "неверный пароль", отдаём NotFound
        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::NotFound(_))
        ));
    }

    #[sqlx::test]
    async fn validate_by_credentials_no_password_set(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        make_user(&pool, tenant, "alice", None, None, true, false).await;

        let svc = make_service(pool);
        let err = svc
            .validate_by_credentials("alice", b"whatever", tenant, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Login(
                lib_auth::errors::LoginError::PasswordNotSet
            ))
        ));
    }

    // =============================================================
    // Roles
    // =============================================================

    #[sqlx::test]
    async fn aggregate_perms_multiple_roles(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let r1 = make_role(&pool, tenant, "a", 0b0001).await;
        let r2 = make_role(&pool, tenant, "b", 0b0100).await;
        let user = make_user(&pool, tenant, "alice", None, None, true, false).await;
        link_role(&pool, tenant, user, r1).await;
        link_role(&pool, tenant, user, r2).await;

        let svc = make_service(pool);
        let validated = svc.validate_by_id(user, tenant, None).await.unwrap();

        assert_eq!(validated.perms.to_bits(), 0b0101);
    }

    #[sqlx::test]
    async fn add_and_remove_role(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let role = make_role(&pool, tenant, "user", 0b0011).await;
        let user = make_user(&pool, tenant, "alice", None, None, true, false).await;

        let svc = make_service(pool);
        let actor = UserId::nil();

        // Изначально нет ролей
        let v = svc.validate_by_id(user, tenant, None).await.unwrap();
        assert_eq!(v.perms.to_bits(), 0);

        // Добавили
        svc.add_role(tenant, user, role, actor).await.unwrap();
        let v = svc.validate_by_id(user, tenant, None).await.unwrap();
        assert_eq!(v.perms.to_bits(), 0b0011);

        // Убрали
        svc.remove_role(tenant, user, role).await.unwrap();
        let v = svc.validate_by_id(user, tenant, None).await.unwrap();
        assert_eq!(v.perms.to_bits(), 0);
    }

    #[sqlx::test]
    async fn perms_isolated_between_tenants(pool: PgPool) {
        let ta = make_tenant(&pool, "a").await;
        let tb = make_tenant(&pool, "b").await;

        // В тенанте A роль с битом 1, в B — с битом 2
        let ra = make_role(&pool, ta, "role", 0b0001).await;
        let rb = make_role(&pool, tb, "role", 0b0010).await;

        let user_a = make_user(&pool, ta, "alice", None, None, true, false).await;
        let user_b = make_user(&pool, tb, "alice", None, None, true, false).await;

        link_role(&pool, ta, user_a, ra).await;
        link_role(&pool, tb, user_b, rb).await;

        let svc = make_service(pool);

        let va = svc.validate_by_id(user_a, ta, None).await.unwrap();
        let vb = svc.validate_by_id(user_b, tb, None).await.unwrap();

        assert_eq!(va.perms.to_bits(), 0b0001);
        assert_eq!(vb.perms.to_bits(), 0b0010);
    }

    // =============================================================
    // update_password
    // =============================================================

    #[sqlx::test]
    async fn update_password_then_login(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let hashers = Hashers::from_config().unwrap();

        let content = grapple_pwd::ContentToHash::with_random_salt(
            lib_protocol::bytes::Bytes::from_static(b"old_password"),
        );
        let salt = content.salt;
        let hash = hashers.pwd.hash(content).await.unwrap();

        let user = make_user(&pool, tenant, "alice", Some(hash), salt, true, false).await;

        let svc = UserService::new(pool, hashers.pwd.clone());
        svc.update_password(tenant, user, b"new_password")
            .await
            .unwrap();

        // Старый пароль не работает
        let err = svc
            .validate_by_credentials("alice", b"old_password", tenant, None)
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Login(
                lib_auth::errors::LoginError::InvalidPassword
            ))
        ));

        // Новый работает
        svc.validate_by_credentials("alice", b"new_password", tenant, None)
            .await
            .unwrap();
    }
}
