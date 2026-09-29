use chrono::{Duration, Utc};
use lib_protocol::PermMask;
use lib_protocol::identifiers::{ClientId, IdUuid, SessionId, TenantId, UserId};
use lib_token::Attributes;
use sqlx::PgPool;

use lib_auth::errors::SessionError;

use crate::config::service_config;
use crate::consts::session as session_consts;
use crate::db::models::session::{
    DbSession, DbSessionByUser, DbSessionRefreshCheck, DbSessionRefreshUpdate, DbSessionRevoke,
    NewDbSession, RefreshValidation, SessionRefreshCheck, UpdateDbSessionRefreshUpdate,
    UpdateDbSessionRevoke,
};
use crate::error::{Error, Result};
use crate::oauth2::SessionSecret;
use crate::oauth2::expectations::SessionExpectations;
use crate::services::ValidatedUser;

pub struct SessionService {
    pool: PgPool,
}

impl SessionService {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Сессия для авторизованного юзера.
    pub async fn create<'a>(
        &self,
        user: &ValidatedUser,
        client_id: ClientId,
    ) -> Result<(NewDbSession, SessionSecret)> {
        self.insert_new(Some(user.id), client_id, user.attributes, user.perms)
            .await
    }

    /// Сессия для client_credentials — без `user_id`.
    pub async fn create_for_client<'a>(
        &self,
        client_id: ClientId,
        attributes: Attributes,
        perms: PermMask,
    ) -> Result<(NewDbSession, SessionSecret)> {
        self.insert_new(None, client_id, attributes, perms).await
    }

    pub async fn find_by_id(&self, tenant_id: TenantId, id: SessionId) -> Result<DbSession> {
        DbSession::find_by_pk(&self.pool, tenant_id, id)
            .await?
            .ok_or_else(|| Error::Auth(SessionError::NotFound.into()))
    }

    pub async fn find_for_refresh(
        &self,
        tenant_id: TenantId,
        id: SessionId,
    ) -> Result<SessionRefreshCheck> {
        DbSessionRefreshCheck::find_by_pk(&self.pool, tenant_id, id)
            .await?
            .ok_or_else(|| Error::Auth(SessionError::NotFound.into()))
    }

    /// Полный refresh-flow: verify → extend (rolling + hard cap) → rotate+update.
    /// Возвращает новый `SessionSecret`.
    ///
    /// Все проверки — в `SessionRefreshCheck::validate`. Здесь только
    /// оркестрация: если `Compromised` — делаем revoke; если `Dead` — ошибка;
    /// если `Valid` — extend + rotate.
    ///
    /// Один UPDATE в конце, чтобы при падении предыдущих шагов сессия осталась
    /// в исходном состоянии — старый refresh остаётся валидным.
    pub async fn refresh(
        &self,
        session: &SessionRefreshCheck,
        old_secret: &SessionSecret,
        new_perms: PermMask,
        expected: SessionExpectations,
    ) -> Result<SessionSecret> {
        match session.validate(old_secret, expected) {
            RefreshValidation::Valid => {}
            RefreshValidation::Compromised => {
                tracing::warn!(
                    tenant_id = %session.tenant_id,
                    session_id = %session.id,
                    "refresh secret mismatch — session compromised, revoking",
                );
                self.revoke_by_pk(session.tenant_id, session.id).await?;
                return Err(Error::Auth(SessionError::Compromised.into()));
            }
            RefreshValidation::Dead(e) => {
                return Err(Error::Auth(e));
            }
        }

        let now = Utc::now();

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
                    tenant_id = %session.tenant_id,
                    session_id = %session.id,
                    "session reached max lifetime, revoking",
                );
                self.revoke_by_pk(session.tenant_id, session.id).await?;
                return Err(Error::Auth(SessionError::Expired.into()));
            }
            expiry
        } else {
            session.expires_at
        };

        // Rotate.
        let new_secret = SessionSecret::try_rand()?;
        let new_hash = new_secret.hash().as_bytes_array();
        let new_rotation = session.rotation_count + 1;

        // Один UPDATE: hash, rotation, expires_at, last_activity, perms.
        // Не трогает ip/ua/client_id — они не меняются при refresh.
        DbSessionRefreshUpdate::update(
            &self.pool,
            UpdateDbSessionRefreshUpdate {
                tenant_id: session.tenant_id,
                id: session.id,
                refresh_hash: new_hash,
                perms: new_perms,
                rotation_count: new_rotation,
                expires_at,
                last_activity: now,
            },
        )
        .await?;

        Ok(new_secret)
    }

    /// Инвалидирует сессию по требованию OIDC `prompt=login`.
    ///
    /// Семантически — то же, что `revoke_by_pk`, но отдельное имя,
    /// чтобы:
    /// 1. Было видно в логах, **почему** сессия отозвана.
    /// 2. Можно было добавить аудит/метрики, не трогая refresh-flow.
    ///
    /// Если сессии нет — no-op, не ошибка (юзер мог прийти без cookie).
    pub async fn invalidate_for_reauth(&self, tenant_id: TenantId, id: SessionId) -> Result<()> {
        tracing::info!(
            tenant_id = %tenant_id,
            session_id = %id,
            reason = "prompt=login",
            "invalidating session for forced re-authentication",
        );

        self.revoke_by_pk(tenant_id, id).await
    }

    /// Отозвать конкретную сессию.
    pub async fn revoke_by_pk(&self, tenant_id: TenantId, id: SessionId) -> Result<()> {
        DbSessionRevoke::update(
            &self.pool,
            UpdateDbSessionRevoke {
                tenant_id,
                id,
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
        let rows =
            DbSessionByUser::find_all_by_user_id(&self.pool, tenant_id, Some(user_id)).await?;

        let mut revoked = 0;
        for row in rows {
            if row.id == keep || row.is_revoked {
                continue;
            }
            DbSessionRevoke::update(
                &self.pool,
                UpdateDbSessionRevoke {
                    tenant_id: row.tenant_id,
                    id: row.id,
                    is_revoked: true,
                    refresh_hash: [0u8; 32],
                },
            )
            .await?;
            revoked += 1;
        }
        Ok(revoked)
    }

    async fn insert_new<'a>(
        &self,
        user_id: Option<UserId>,
        client_id: ClientId,
        attributes: Attributes,
        perms: PermMask,
    ) -> Result<(NewDbSession, SessionSecret)> {
        let session_id = SessionId::now_v7();
        let secret = SessionSecret::try_rand()?;
        let now = Utc::now();
        let expires_at = now + Duration::seconds(service_config().SESSION_EXP_DURATION_SEC as i64);

        let row = NewDbSession {
            tenant_id: attributes.tenant_id,
            id: session_id,
            user_id,
            client_id,
            refresh_hash: secret.hash().as_bytes_array(),
            region: attributes.region,
            trust_level: attributes.trust_level,
            flags: attributes.flags,
            perms,
            rotation_count: 0,
            is_revoked: false,
            expires_at,
            last_activity: now,
        };

        DbSession::insert(&self.pool, row.clone()).await?;

        Ok((row, secret))
    }
}

#[cfg(test)]
mod tests {
    use crate::{oauth2::expectations::SessionExpectations, test_utils::*};
    use lib_auth::errors::{MatchingError, SessionError};
    use lib_protocol::{
        PermMask,
        identifiers::{IdUuid, SessionId},
    };
    use lib_sqlx::AsDb;

    fn exp_for(
        tenant: lib_protocol::identifiers::TenantId,
        client: lib_protocol::identifiers::ClientId,
        user: Option<lib_protocol::identifiers::UserId>,
    ) -> SessionExpectations {
        SessionExpectations {
            tenant_id: tenant,
            client_id: client,
            user_id: user,
        }
    }

    // =============================================================
    // create
    // =============================================================

    #[sqlx::test]
    async fn create_returns_session_and_secret(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, secret) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();

        assert_eq!(session.tenant_id, tenant);
        assert_eq!(session.user_id, Some(user_id));
        assert_eq!(session.client_id, client);
        assert!(!session.is_revoked);
        assert_eq!(session.rotation_count, 0);
        assert_eq!(session.refresh_hash, secret.hash().as_bytes_array());
        assert_eq!(session.perms, DEFAULT_SESSION_PERMS);
    }

    #[sqlx::test]
    async fn create_for_client_no_user(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, _secret) = svc
            .create_for_client(client, attrs(tenant), PermMask::none())
            .await
            .unwrap();

        assert_eq!(session.user_id, None);
        assert_eq!(session.client_id, client);
        assert_eq!(session.perms.to_bits(), 0);
    }

    // =============================================================
    // find_*
    // =============================================================

    #[sqlx::test]
    async fn find_by_id_ok(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, _) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();

        let found = svc.find_by_id(tenant, session.id).await.unwrap();
        assert_eq!(found.id(), session.id);
    }

    #[sqlx::test]
    async fn find_by_id_not_found(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let svc = make_session_service(pool);

        let err = svc
            .find_by_id(tenant, SessionId::now_v7())
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Session(SessionError::NotFound))
        ));
    }

    #[sqlx::test]
    async fn find_for_refresh_not_found(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let svc = make_session_service(pool);

        let err = svc
            .find_for_refresh(tenant, SessionId::now_v7())
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Session(SessionError::NotFound))
        ));
    }

    // =============================================================
    // refresh — happy path
    // =============================================================

    #[sqlx::test]
    async fn refresh_rotates_secret_and_rotation(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, old_secret) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();

        let check = svc.find_for_refresh(tenant, session.id).await.unwrap();

        let new_secret = svc
            .refresh(
                &check,
                &old_secret,
                DEFAULT_SESSION_PERMS,
                exp_for(tenant, client, Some(user_id)),
            )
            .await
            .unwrap();

        assert_ne!(
            old_secret.hash().as_bytes_array(),
            new_secret.hash().as_bytes_array()
        );

        let after = svc.find_by_id(tenant, session.id).await.unwrap();
        assert_eq!(after.refresh_hash, new_secret.hash().as_bytes_array());
        assert_eq!(after.rotation_count, 1);
        assert_eq!(after.perms(), DEFAULT_SESSION_PERMS);
    }

    #[sqlx::test]
    async fn refresh_rejects_wrong_client_id(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client_a = make_client(&pool, tenant).await;
        let client_b = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, secret) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client_a)
            .await
            .unwrap();

        let check = svc.find_for_refresh(tenant, session.id).await.unwrap();

        let err = svc
            .refresh(
                &check,
                &secret,
                DEFAULT_SESSION_PERMS,
                exp_for(tenant, client_b, Some(user_id)),
            )
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Matching(
                MatchingError::ClientIdNotMatching
            ))
        ));
    }

    #[sqlx::test]
    async fn refresh_rejects_wrong_tenant(pool: sqlx::PgPool) {
        let ta = make_tenant(&pool, "a").await;
        let tb = make_tenant(&pool, "b").await;
        let client = make_client(&pool, ta).await;
        let user_id = make_user(&pool, ta).await;

        let svc = make_session_service(pool.clone());
        let (session, secret) = svc
            .create(&validated(user_id, ta, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();

        let check = svc.find_for_refresh(ta, session.id).await.unwrap();

        let err = svc
            .refresh(
                &check,
                &secret,
                DEFAULT_SESSION_PERMS,
                exp_for(tb, client, Some(user_id)),
            )
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Matching(
                MatchingError::TenantIdNotMatching
            ))
        ));
    }

    #[sqlx::test]
    async fn refresh_updates_perms(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, old_secret) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();

        assert_eq!(session.perms.to_bits(), 0b1111);

        let check = svc.find_for_refresh(tenant, session.id).await.unwrap();

        let new_perms = PermMask::from_bits(0b0001);
        let _ = svc
            .refresh(
                &check,
                &old_secret,
                new_perms,
                exp_for(tenant, client, Some(user_id)),
            )
            .await
            .unwrap();

        let after = svc.find_by_id(tenant, session.id).await.unwrap();
        assert_eq!(after.perms(), new_perms);
    }

    #[sqlx::test]
    async fn refresh_preserves_ip_ua_ids(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, secret) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();

        let check = svc.find_for_refresh(tenant, session.id).await.unwrap();
        let _ = svc
            .refresh(
                &check,
                &secret,
                DEFAULT_SESSION_PERMS,
                exp_for(tenant, client, Some(user_id)),
            )
            .await
            .unwrap();

        let after = svc.find_by_id(tenant, session.id).await.unwrap();
        assert_eq!(after.client_id(), session.client_id);
        assert_eq!(after.tenant_id(), session.tenant_id);
        assert_eq!(after.user_id(), session.user_id);
    }

    // =============================================================
    // refresh — error paths
    // =============================================================

    #[sqlx::test]
    async fn refresh_old_secret_compromised(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, old_secret) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();

        // first refresh
        let check = svc.find_for_refresh(tenant, session.id).await.unwrap();
        let _ = svc
            .refresh(
                &check,
                &old_secret,
                DEFAULT_SESSION_PERMS,
                exp_for(tenant, client, Some(user_id)),
            )
            .await
            .unwrap();

        // replay old
        let check2 = svc.find_for_refresh(tenant, session.id).await.unwrap();
        let err = svc
            .refresh(
                &check2,
                &old_secret,
                DEFAULT_SESSION_PERMS,
                exp_for(tenant, client, Some(user_id)),
            )
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Session(SessionError::Compromised))
        ));

        let after = svc.find_by_id(tenant, session.id).await.unwrap();
        assert!(after.is_revoked);
    }

    #[sqlx::test]
    async fn refresh_wrong_secret_compromised(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, _) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();

        let check = svc.find_for_refresh(tenant, session.id).await.unwrap();

        let wrong = make_session_secret();
        let err = svc
            .refresh(
                &check,
                &wrong,
                DEFAULT_SESSION_PERMS,
                exp_for(tenant, client, Some(user_id)),
            )
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Session(SessionError::Compromised))
        ));
    }

    #[sqlx::test]
    async fn refresh_revoked(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, secret) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();

        svc.revoke_by_pk(session.tenant_id, session.id)
            .await
            .unwrap();

        let check = svc.find_for_refresh(tenant, session.id).await.unwrap();
        let err = svc
            .refresh(
                &check,
                &secret,
                DEFAULT_SESSION_PERMS,
                exp_for(tenant, client, Some(user_id)),
            )
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Session(SessionError::Revoked))
        ));
    }

    #[sqlx::test]
    async fn refresh_expired(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, secret) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();

        sqlx::query(
            "UPDATE sessions SET expires_at = now() - interval '1 hour'
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant.as_db())
        .bind(session.id.as_db())
        .execute(&pool)
        .await
        .unwrap();

        let check = svc.find_for_refresh(tenant, session.id).await.unwrap();
        let err = svc
            .refresh(
                &check,
                &secret,
                DEFAULT_SESSION_PERMS,
                exp_for(tenant, client, Some(user_id)),
            )
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Session(SessionError::Expired))
        ));
    }

    #[sqlx::test]
    async fn refresh_revokes_when_max_lifetime_reached(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, secret) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();

        // `sessions_protect_created_at` — BEFORE UPDATE триггер, который
        // откатывает `NEW.created_at = OLD.created_at`. Чтобы тест мог
        // сдвинуть created_at в прошлое (за hard cap), временно его снимаем.
        sqlx::query("ALTER TABLE sessions DISABLE TRIGGER sessions_protect_created_at")
            .execute(&pool)
            .await
            .unwrap();

        let res = sqlx::query(
            "UPDATE sessions
             SET created_at = now() - interval '2 years',
                 expires_at = now() + interval '1 hour'
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant.as_db())
        .bind(session.id.as_db())
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query("ALTER TABLE sessions ENABLE TRIGGER sessions_protect_created_at")
            .execute(&pool)
            .await
            .unwrap();

        assert_eq!(res.rows_affected(), 1, "UPDATE must affect the session");

        let check = svc.find_for_refresh(tenant, session.id).await.unwrap();

        assert!(
            check.created_at < chrono::Utc::now() - chrono::Duration::days(700),
            "trigger disable failed: created_at = {}, expected < {}",
            check.created_at,
            chrono::Utc::now() - chrono::Duration::days(700)
        );

        let err = svc
            .refresh(
                &check,
                &secret,
                DEFAULT_SESSION_PERMS,
                exp_for(tenant, client, Some(user_id)),
            )
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Session(SessionError::Expired))
        ));

        let after = svc.find_by_id(tenant, session.id).await.unwrap();
        assert!(after.is_revoked);
    }

    // =============================================================
    // revoke
    // =============================================================

    #[sqlx::test]
    async fn revoke_by_pk_marks_revoked_and_clears_hash(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, _) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();

        svc.revoke_by_pk(session.tenant_id, session.id)
            .await
            .unwrap();

        let after = svc.find_by_id(tenant, session.id).await.unwrap();
        assert!(after.is_revoked);
        assert_eq!(after.refresh_hash, [0u8; 32]);
    }

    #[sqlx::test]
    async fn revoke_all_except_keeps_current(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());

        let (s1, _) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();
        let (s2, _) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();
        let (s3, _) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();

        let current = s2.id;
        let revoked = svc
            .revoke_all_except(tenant, user_id, current)
            .await
            .unwrap();
        assert_eq!(revoked, 2);

        assert!(svc.find_by_id(tenant, s1.id).await.unwrap().is_revoked);
        assert!(!svc.find_by_id(tenant, s2.id).await.unwrap().is_revoked);
        assert!(svc.find_by_id(tenant, s3.id).await.unwrap().is_revoked);
    }

    #[sqlx::test]
    async fn revoke_all_except_zero_when_no_other_sessions(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (s, _) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();

        let revoked = svc.revoke_all_except(tenant, user_id, s.id).await.unwrap();
        assert_eq!(revoked, 0);
    }

    #[sqlx::test]
    async fn revoke_all_except_skips_already_revoked(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());

        let (s1, _) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();
        let (s2, _) = svc
            .create(&validated(user_id, tenant, DEFAULT_SESSION_PERMS), client)
            .await
            .unwrap();

        svc.revoke_by_pk(s1.tenant_id, s1.id).await.unwrap();

        let revoked = svc.revoke_all_except(tenant, user_id, s2.id).await.unwrap();
        assert_eq!(revoked, 0);
    }

    // =============================================================
    // tenant isolation
    // =============================================================

    #[sqlx::test]
    async fn session_isolated_between_tenants(pool: sqlx::PgPool) {
        let ta = make_tenant(&pool, "a").await;
        let tb = make_tenant(&pool, "b").await;
        let ca = make_client(&pool, ta).await;
        let ua = make_user(&pool, ta).await;

        let svc = make_session_service(pool.clone());
        let (s, _) = svc
            .create(&validated(ua, ta, DEFAULT_SESSION_PERMS), ca)
            .await
            .unwrap();

        let r = svc.find_by_id(tb, s.id).await;
        assert!(matches!(
            r,
            Err(crate::Error::Auth(lib_auth::Error::Session(
                SessionError::NotFound
            )))
        ));
    }
}
