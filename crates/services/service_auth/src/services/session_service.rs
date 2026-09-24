use chrono::{Duration, Utc};
use lib_protocol::identifiers::{ClientId, IdUuid, SessionId, TenantId, UserId};
use lib_protocol::{PermMask, uuid};
use lib_token::Attributes;
use sqlx::PgPool;

use lib_auth::errors::SessionError;

use crate::config::service_config;
use crate::consts::session as session_consts;
use crate::db::models::session::{
    DbSession, DbSessionRefreshCheck, DbSessionRefreshUpdate, DbSessionRevoke,
};
use crate::error::{Error, Result};
use crate::oauth2::SessionSecret;
use crate::services::ValidatedUser;

pub struct SessionService {
    pool: PgPool,
}

impl SessionService {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Сессия для авторизованного юзера.
    pub async fn create(
        &self,
        user: &ValidatedUser,
        client_id: ClientId,
        ip: Option<String>,
        user_agent: Option<String>,
    ) -> Result<(DbSession, SessionSecret)> {
        self.insert_new(
            Some(user.id),
            client_id,
            user.attributes,
            user.perms,
            ip,
            user_agent,
        )
        .await
    }

    /// Сессия для client_credentials — без `user_id`.
    pub async fn create_for_client(
        &self,
        client_id: ClientId,
        attributes: Attributes,
        perms: PermMask,
        ip: Option<String>,
        user_agent: Option<String>,
    ) -> Result<(DbSession, SessionSecret)> {
        self.insert_new(None, client_id, attributes, perms, ip, user_agent)
            .await
    }

    pub async fn find_by_id(&self, tenant_id: TenantId, id: SessionId) -> Result<DbSession> {
        DbSession::find_by_pk(&self.pool, tenant_id.as_u32() as i64, id.as_uuid())
            .await?
            .ok_or_else(|| Error::Auth(SessionError::NotFound.into()))
    }

    pub async fn find_for_refresh(
        &self,
        tenant_id: TenantId,
        id: SessionId,
    ) -> Result<DbSessionRefreshCheck> {
        DbSessionRefreshCheck::find_by_pk(&self.pool, tenant_id.as_u32() as i64, id.as_uuid())
            .await?
            .ok_or_else(|| Error::Auth(SessionError::NotFound.into()))
    }

    /// Полный refresh-flow: verify → extend (rolling + hard cap) → rotate+update.
    /// Возвращает новый `SessionSecret`.
    ///
    /// Один UPDATE в конце, чтобы при падении предыдущих шагов сессия осталась
    /// в исходном состоянии — старый refresh остаётся валидным.
    pub async fn refresh(
        &self,
        session: &DbSessionRefreshCheck,
        old_secret: &SessionSecret,
    ) -> Result<SessionSecret> {
        if session.is_revoked {
            return Err(Error::Auth(SessionError::Revoked.into()));
        }
        let now = Utc::now();
        if session.expires_at <= now {
            return Err(Error::Auth(SessionError::Expired.into()));
        }

        // Compromise check: несовпадение = сигнал утечки, убиваем сессию.
        if !old_secret.hash().ct_eq_bytes(&session.refresh_hash) {
            tracing::warn!(
                tenant_id = session.tenant_id,
                session_id = %session.id,
                "refresh secret mismatch — session compromised, revoking"
            );
            self.revoke_by_pk(session.tenant_id, session.id).await?;
            return Err(Error::Auth(SessionError::Compromised.into()));
        }

        // Extend: rolling expiration + hard cap. Если продление не нужно —
        // `expires_at` остаётся прежним.
        let threshold = Duration::seconds(session_consts::REFRESH_THRESHOLD_SEC);
        let expires_at = if session.expires_at - now < threshold {
            let max_lifetime =
                session.created_at + Duration::seconds(session_consts::MAX_SESSION_LIFETIME_SEC);
            let proposed =
                now + Duration::seconds(service_config().SESSION_EXP_DURATION_SEC as i64);
            let expiry = proposed.min(max_lifetime);

            if expiry <= now {
                tracing::warn!(
                    tenant_id = session.tenant_id,
                    session_id = %session.id,
                    "session reached max lifetime, revoking"
                );
                self.revoke_by_pk(session.tenant_id, session.id).await?;
                return Err(Error::Auth(SessionError::Expired.into()));
            }
            expiry
        } else {
            session.expires_at
        };

        // Rotate
        let new_secret = SessionSecret::try_rand()?;
        let new_hash = new_secret.hash().as_bytes_array();
        let new_rotation = session.rotation_count + 1;

        // Один UPDATE: hash, rotation, expires_at, last_activity.
        // Не трогает ip/ua/perms/client_id — они не меняются при refresh.
        DbSessionRefreshUpdate::update(
            &self.pool,
            &DbSessionRefreshUpdate {
                tenant_id: session.tenant_id,
                id: session.id,
                refresh_hash: new_hash,
                rotation_count: new_rotation,
                expires_at,
                last_activity: now,
            },
        )
        .await?;

        Ok(new_secret)
    }

    /// Отозвать конкретную сессию.
    pub async fn revoke_by_pk(&self, tenant_id: i64, id: uuid::Uuid) -> Result<()> {
        let user_id = DbSessionRevoke::find_by_pk(&self.pool, tenant_id, id)
            .await?
            .and_then(|r| r.user_id);

        DbSessionRevoke::update(
            &self.pool,
            &DbSessionRevoke {
                tenant_id,
                id,
                user_id,
                is_revoked: true,
                refresh_hash: [0u8; 32],
            },
        )
        .await?;
        Ok(())
    }

    /// Отозвать все сессии юзера, кроме указанной.
    pub async fn revoke_all_except(
        &self,
        tenant_id: TenantId,
        user_id: UserId,
        keep: SessionId,
    ) -> Result<usize> {
        let rows = DbSessionRevoke::find_all_by_user_id(
            &self.pool,
            tenant_id.as_u32() as i64,
            Some(user_id.as_uuid()),
        )
        .await?;

        let mut revoked = 0;
        for row in rows {
            if row.id == keep.as_uuid() || row.is_revoked {
                continue;
            }
            DbSessionRevoke::update(
                &self.pool,
                &DbSessionRevoke {
                    tenant_id: row.tenant_id,
                    id: row.id,
                    user_id: row.user_id,
                    is_revoked: true,
                    refresh_hash: [0u8; 32],
                },
            )
            .await?;
            revoked += 1;
        }
        Ok(revoked)
    }

    async fn insert_new(
        &self,
        user_id: Option<UserId>,
        client_id: ClientId,
        attributes: Attributes,
        perms: PermMask,
        ip: Option<String>,
        user_agent: Option<String>,
    ) -> Result<(DbSession, SessionSecret)> {
        let session_id = SessionId::now_v7();
        let secret = SessionSecret::try_rand()?;
        let now = Utc::now();
        let expires_at = now + Duration::seconds(service_config().SESSION_EXP_DURATION_SEC as i64);

        let row = DbSession {
            tenant_id: attributes.tenant_id.as_u32() as i64,
            id: session_id.as_uuid(),
            user_id: user_id.map(|u| u.as_uuid()),
            client_id: client_id.as_uuid(),
            refresh_hash: secret.hash().as_bytes_array(),
            region: attributes.region as i16,
            trust_level: attributes.trust_level as i16,
            flags: attributes.flags.0 as i32,
            perms: perms.to_bytes(),
            ip_address: ip,
            user_agent,
            rotation_count: 0,
            is_revoked: false,
            expires_at,
            last_activity: now,
            created_at: now,
            updated_at: None,
        };

        DbSession::insert(&self.pool, row.clone()).await?;

        Ok((row, secret))
    }
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, Utc};
    use lib_protocol::{
        Flags, PermMask, Region, TrustLevel,
        identifiers::{ClientId, IdUuid, SessionId, TenantId, UserId},
        uuid,
    };
    use lib_sqlx::sqlx::PgPool;
    use lib_token::Attributes;

    use crate::{
        db::models::{client::DbClient, tenant::DbTenant, user::DbUser},
        oauth2::SessionSecret,
        services::{SessionService, ValidatedUser},
    };

    // =============================================================
    // Helpers
    // =============================================================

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

    async fn make_client(pool: &PgPool, tenant: TenantId) -> ClientId {
        let id = DbClient::insert(
            pool,
            DbClient {
                tenant_id: tenant.as_u32() as i64,
                id: uuid::Uuid::nil(),
                perms: PermMask::none().to_bytes(),
                is_private: false,
                require_consent: false,
                is_active: true,
                app_name: "test".into(),
                description: None,
                base_url: None,
                website_url: None,
                redirect_uris: vec![],
                allowed_subdomains: vec![],
                developer_id: None,
                secret_hash: None,
                secret_salt: None,
                created_at: Utc::now(),
                created_by: uuid::Uuid::nil(),
                updated_at: None,
                updated_by: None,
            },
        )
        .await
        .unwrap();
        ClientId::from_uuid(id)
    }

    async fn make_user(pool: &PgPool, tenant: TenantId) -> UserId {
        let id = DbUser::insert(
            pool,
            DbUser {
                tenant_id: tenant.as_u32() as i64,
                id: uuid::Uuid::nil(),
                username: "alice".into(),
                emails: vec![],
                region: Region::Europe as i16,
                trust_level: TrustLevel::User as i16,
                flags: 0,
                is_active: true,
                is_deleted: false,
                pwd_hash: None,
                pwd_salt: None,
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

    fn attrs(tenant: TenantId) -> Attributes {
        Attributes {
            tenant_id: tenant,
            region: Region::Europe,
            trust_level: TrustLevel::User,
            flags: Flags(0),
            _reserved: 0,
        }
    }

    fn validated(user_id: UserId, tenant: TenantId) -> ValidatedUser {
        ValidatedUser {
            id: user_id,
            username: "alice".into(),
            perms: PermMask::from_bits(0b1111),
            attributes: attrs(tenant),
        }
    }

    // =============================================================
    // create
    // =============================================================

    #[sqlx::test]
    async fn create_returns_session_and_secret(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = SessionService::new(pool.clone());
        let (session, secret) = svc
            .create(&validated(user_id, tenant), client, None, None)
            .await
            .unwrap();

        assert_eq!(session.tenant_id, tenant.as_u32() as i64);
        assert_eq!(session.user_id, Some(user_id.as_uuid()));
        assert_eq!(session.client_id, client.as_uuid());
        assert!(!session.is_revoked);
        assert_eq!(session.rotation_count, 0);
        assert_eq!(session.refresh_hash, secret.hash().as_bytes_array());
    }

    #[sqlx::test]
    async fn create_for_client_no_user(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;

        let svc = SessionService::new(pool.clone());
        let (session, _secret) = svc
            .create_for_client(client, attrs(tenant), PermMask::none(), None, None)
            .await
            .unwrap();

        assert_eq!(session.user_id, None);
        assert_eq!(session.client_id, client.as_uuid());
    }

    // =============================================================
    // refresh
    // =============================================================

    #[sqlx::test]
    async fn refresh_rotates_secret(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = SessionService::new(pool.clone());
        let (session, old_secret) = svc
            .create(&validated(user_id, tenant), client, None, None)
            .await
            .unwrap();

        let check = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();

        let new_secret = svc.refresh(&check, &old_secret).await.unwrap();

        // Секрет изменился
        assert_ne!(
            old_secret.hash().as_bytes_array(),
            new_secret.hash().as_bytes_array()
        );

        // В БД — новый hash
        let after = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
        assert_eq!(after.refresh_hash, new_secret.hash().as_bytes_array());
        assert_eq!(after.rotation_count, 1);
    }

    #[sqlx::test]
    async fn refresh_with_old_secret_is_compromised(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = SessionService::new(pool.clone());
        let (session, old_secret) = svc
            .create(&validated(user_id, tenant), client, None, None)
            .await
            .unwrap();

        let check = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();

        // Первый refresh — ок
        let _ = svc.refresh(&check, &old_secret).await.unwrap();

        // Второй refresh с тем же старым секретом — compromised
        let check2 = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();

        let err = svc.refresh(&check2, &old_secret).await.unwrap_err();
        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Session(
                lib_auth::errors::SessionError::Compromised
            ))
        ));

        // Сессия отозвана
        let after = svc
            .find_by_id(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
        assert!(after.is_revoked);
    }

    #[sqlx::test]
    async fn refresh_with_wrong_secret_is_compromised(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = SessionService::new(pool.clone());
        let (session, _) = svc
            .create(&validated(user_id, tenant), client, None, None)
            .await
            .unwrap();

        let check = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();

        let wrong = SessionSecret::try_rand().unwrap();
        let err = svc.refresh(&check, &wrong).await.unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Session(
                lib_auth::errors::SessionError::Compromised
            ))
        ));
    }

    #[sqlx::test]
    async fn refresh_revoked_session(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = SessionService::new(pool.clone());
        let (session, secret) = svc
            .create(&validated(user_id, tenant), client, None, None)
            .await
            .unwrap();

        svc.revoke_by_pk(session.tenant_id, session.id)
            .await
            .unwrap();

        let check = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();

        let err = svc.refresh(&check, &secret).await.unwrap_err();
        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Session(
                lib_auth::errors::SessionError::Revoked
            ))
        ));
    }

    // =============================================================
    // revoke
    // =============================================================

    #[sqlx::test]
    async fn revoke_by_pk_marks_revoked(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = SessionService::new(pool.clone());
        let (session, _) = svc
            .create(&validated(user_id, tenant), client, None, None)
            .await
            .unwrap();

        svc.revoke_by_pk(session.tenant_id, session.id)
            .await
            .unwrap();

        let after = svc
            .find_by_id(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
        assert!(after.is_revoked);
        assert_eq!(after.refresh_hash, [0u8; 32]);
    }

    #[sqlx::test]
    async fn revoke_all_except_keeps_current(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = SessionService::new(pool.clone());

        let (s1, _) = svc
            .create(&validated(user_id, tenant), client, None, None)
            .await
            .unwrap();
        let (s2, _) = svc
            .create(&validated(user_id, tenant), client, None, None)
            .await
            .unwrap();
        let (s3, _) = svc
            .create(&validated(user_id, tenant), client, None, None)
            .await
            .unwrap();

        let current = SessionId::from_uuid(s2.id);
        let revoked = svc
            .revoke_all_except(tenant, user_id, current)
            .await
            .unwrap();

        assert_eq!(revoked, 2);

        let after1 = svc
            .find_by_id(tenant, SessionId::from_uuid(s1.id))
            .await
            .unwrap();
        let after2 = svc
            .find_by_id(tenant, SessionId::from_uuid(s2.id))
            .await
            .unwrap();
        let after3 = svc
            .find_by_id(tenant, SessionId::from_uuid(s3.id))
            .await
            .unwrap();

        assert!(after1.is_revoked);
        assert!(!after2.is_revoked, "current session must be kept");
        assert!(after3.is_revoked);
    }

    #[sqlx::test]
    async fn session_isolated_between_tenants(pool: PgPool) {
        let ta = make_tenant(&pool, "a").await;
        let tb = make_tenant(&pool, "b").await;
        let ca = make_client(&pool, ta).await;
        let ua = make_user(&pool, ta).await;

        let svc = SessionService::new(pool.clone());
        let (s, _) = svc
            .create(&validated(ua, ta), ca, None, None)
            .await
            .unwrap();

        // Пытаемся найти сессию через другой тенант — пусто
        let r = svc.find_by_id(tb, SessionId::from_uuid(s.id)).await;
        assert!(matches!(
            r,
            Err(crate::Error::Auth(lib_auth::Error::Session(
                lib_auth::errors::SessionError::NotFound
            )))
        ));
    }

    #[sqlx::test]
    async fn refresh_preserves_ip_and_ua(pool: PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = SessionService::new(pool.clone());
        let (session, secret) = svc
            .create(
                &validated(user_id, tenant),
                client,
                Some("1.2.3.4".into()),
                Some("UA".into()),
            )
            .await
            .unwrap();

        let check = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
        let _ = svc.refresh(&check, &secret).await.unwrap();

        let after = svc
            .find_by_id(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
        assert_eq!(after.ip_address.as_deref(), Some("1.2.3.4"));
        assert_eq!(after.user_agent.as_deref(), Some("UA"));
    }
}
