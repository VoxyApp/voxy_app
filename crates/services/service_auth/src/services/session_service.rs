use chrono::{Duration, Utc};
use lib_protocol::identifiers::{ClientId, IdUuid, SessionId, TenantId, UserId};
use lib_protocol::{PermMask, uuid};
use lib_token::Attributes;
use sqlx::PgPool;

use lib_auth::errors::{MatchingError, SessionError};

use crate::config::service_config;
use crate::consts::session as session_consts;
use crate::db::models::session::{
    DbSession, DbSessionByUser, DbSessionRefreshCheck, DbSessionRefreshUpdate, DbSessionRevoke,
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
        new_perms: PermMask,
        expected_client_id: ClientId,
    ) -> Result<SessionSecret> {
        if session.client_id != expected_client_id.as_uuid() {
            return Err(Error::Auth(MatchingError::ClientIdNotMatching.into()));
        }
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
                perms: new_perms.to_bytes(),
            },
        )
        .await?;

        Ok(new_secret)
    }

    /// Отозвать конкретную сессию.
    pub async fn revoke_by_pk(&self, tenant_id: i64, id: uuid::Uuid) -> Result<()> {
        DbSessionRevoke::update(
            &self.pool,
            &DbSessionRevoke {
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
        let rows = DbSessionByUser::find_all_by_user_id(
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
    use lib_auth::errors::{MatchingError, SessionError};
    use lib_protocol::{
        PermMask,
        identifiers::{IdUuid, SessionId},
    };

    use super::SessionService;
    use crate::test_utils::*;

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
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
            .await
            .unwrap();

        assert_eq!(session.tenant_id, tenant.as_u32() as i64);
        assert_eq!(session.user_id, Some(user_id.as_uuid()));
        assert_eq!(session.client_id, client.as_uuid());
        assert!(!session.is_revoked);
        assert_eq!(session.rotation_count, 0);
        assert_eq!(session.refresh_hash, secret.hash().as_bytes_array());
        assert_eq!(PermMask::from_bytes(session.perms), DEFAULT_SESSION_PERMS);
    }

    #[sqlx::test]
    async fn create_for_client_no_user(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, _secret) = svc
            .create_for_client(client, attrs(tenant), PermMask::none(), None, None)
            .await
            .unwrap();

        assert_eq!(session.user_id, None);
        assert_eq!(session.client_id, client.as_uuid());
        assert_eq!(PermMask::from_bytes(session.perms).to_bits(), 0);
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
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
            .await
            .unwrap();

        let found = svc
            .find_by_id(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
        assert_eq!(found.id, session.id);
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
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
            .await
            .unwrap();

        let check = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();

        let new_secret = svc
            .refresh(&check, &old_secret, DEFAULT_SESSION_PERMS, client)
            .await
            .unwrap();

        assert_ne!(
            old_secret.hash().as_bytes_array(),
            new_secret.hash().as_bytes_array()
        );

        let after = svc
            .find_by_id(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
        assert_eq!(after.refresh_hash, new_secret.hash().as_bytes_array());
        assert_eq!(after.rotation_count, 1);
        assert_eq!(PermMask::from_bytes(after.perms), DEFAULT_SESSION_PERMS);
    }

    #[sqlx::test]
    async fn refresh_rejects_wrong_client_id(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client_a = make_client(&pool, tenant).await;
        let client_b = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, secret) = svc
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client_a,
                None,
                None,
            )
            .await
            .unwrap();

        let check = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();

        let err = svc
            .refresh(&check, &secret, DEFAULT_SESSION_PERMS, client_b)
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
    async fn refresh_updates_perms(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, old_secret) = svc
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
            .await
            .unwrap();

        assert_eq!(PermMask::from_bytes(session.perms).to_bits(), 0b1111);

        let check = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();

        let new_perms = PermMask::from_bits(0b0001);
        let _ = svc
            .refresh(&check, &old_secret, new_perms, client)
            .await
            .unwrap();

        let after = svc
            .find_by_id(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
        assert_eq!(PermMask::from_bytes(after.perms), new_perms);
    }

    #[sqlx::test]
    async fn refresh_preserves_ip_ua_ids(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, secret) = svc
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                Some("10.0.0.1".into()),
                Some("Agent/1.0".into()),
            )
            .await
            .unwrap();

        let check = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
        let _ = svc
            .refresh(&check, &secret, DEFAULT_SESSION_PERMS, client)
            .await
            .unwrap();

        let after = svc
            .find_by_id(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
        assert_eq!(after.ip_address.as_deref(), Some("10.0.0.1"));
        assert_eq!(after.user_agent.as_deref(), Some("Agent/1.0"));
        assert_eq!(after.client_id, session.client_id);
        assert_eq!(after.tenant_id, session.tenant_id);
        assert_eq!(after.user_id, session.user_id);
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
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
            .await
            .unwrap();

        // first refresh
        let check = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
        let _ = svc
            .refresh(&check, &old_secret, DEFAULT_SESSION_PERMS, client)
            .await
            .unwrap();

        // replay old
        let check2 = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
        let err = svc
            .refresh(&check2, &old_secret, DEFAULT_SESSION_PERMS, client)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Session(SessionError::Compromised))
        ));

        let after = svc
            .find_by_id(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
        assert!(after.is_revoked);
    }

    #[sqlx::test]
    async fn refresh_wrong_secret_compromised(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (session, _) = svc
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
            .await
            .unwrap();

        let check = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();

        let wrong = make_session_secret();
        let err = svc
            .refresh(&check, &wrong, DEFAULT_SESSION_PERMS, client)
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
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
            .await
            .unwrap();

        svc.revoke_by_pk(session.tenant_id, session.id)
            .await
            .unwrap();

        let check = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
        let err = svc
            .refresh(&check, &secret, DEFAULT_SESSION_PERMS, client)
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
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
            .await
            .unwrap();

        // форсим expires_at в прошлое
        sqlx::query(
            "UPDATE sessions SET expires_at = now() - interval '1 hour'
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant.as_u32() as i64)
        .bind(session.id)
        .execute(&pool)
        .await
        .unwrap();

        let check = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
        let err = svc
            .refresh(&check, &secret, DEFAULT_SESSION_PERMS, client)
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
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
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
        .bind(tenant.as_u32() as i64)
        .bind(session.id)
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query("ALTER TABLE sessions ENABLE TRIGGER sessions_protect_created_at")
            .execute(&pool)
            .await
            .unwrap();

        assert_eq!(res.rows_affected(), 1, "UPDATE must affect the session");

        let check = svc
            .find_for_refresh(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();

        // Sanity check: created_at реально сдвинулся в прошлое.
        assert!(
            check.created_at < chrono::Utc::now() - chrono::Duration::days(700),
            "trigger disable failed: created_at = {}, expected < {}",
            check.created_at,
            chrono::Utc::now() - chrono::Duration::days(700)
        );

        let err = svc
            .refresh(&check, &secret, DEFAULT_SESSION_PERMS, client)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Session(SessionError::Expired))
        ));

        let after = svc
            .find_by_id(tenant, SessionId::from_uuid(session.id))
            .await
            .unwrap();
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
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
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
    async fn revoke_all_except_keeps_current(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());

        let (s1, _) = svc
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
            .await
            .unwrap();
        let (s2, _) = svc
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
            .await
            .unwrap();
        let (s3, _) = svc
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
            .await
            .unwrap();

        let current = SessionId::from_uuid(s2.id);
        let revoked = svc
            .revoke_all_except(tenant, user_id, current)
            .await
            .unwrap();
        assert_eq!(revoked, 2);

        assert!(
            svc.find_by_id(tenant, SessionId::from_uuid(s1.id))
                .await
                .unwrap()
                .is_revoked
        );
        assert!(
            !svc.find_by_id(tenant, SessionId::from_uuid(s2.id))
                .await
                .unwrap()
                .is_revoked
        );
        assert!(
            svc.find_by_id(tenant, SessionId::from_uuid(s3.id))
                .await
                .unwrap()
                .is_revoked
        );
    }

    #[sqlx::test]
    async fn revoke_all_except_zero_when_no_other_sessions(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());
        let (s, _) = svc
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
            .await
            .unwrap();

        let revoked = svc
            .revoke_all_except(tenant, user_id, SessionId::from_uuid(s.id))
            .await
            .unwrap();
        assert_eq!(revoked, 0);
    }

    #[sqlx::test]
    async fn revoke_all_except_skips_already_revoked(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_session_service(pool.clone());

        let (s1, _) = svc
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
            .await
            .unwrap();
        let (s2, _) = svc
            .create(
                &validated(user_id, tenant, DEFAULT_SESSION_PERMS),
                client,
                None,
                None,
            )
            .await
            .unwrap();

        // already revoked
        svc.revoke_by_pk(s1.tenant_id, s1.id).await.unwrap();

        // s2 — current
        let revoked = svc
            .revoke_all_except(tenant, user_id, SessionId::from_uuid(s2.id))
            .await
            .unwrap();

        // s1 уже был revoked — не считаем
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
            .create(&validated(ua, ta, DEFAULT_SESSION_PERMS), ca, None, None)
            .await
            .unwrap();

        let r = svc.find_by_id(tb, SessionId::from_uuid(s.id)).await;
        assert!(matches!(
            r,
            Err(crate::Error::Auth(lib_auth::Error::Session(
                SessionError::NotFound
            )))
        ));
    }
}
