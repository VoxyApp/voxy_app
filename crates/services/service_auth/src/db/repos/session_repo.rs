//! Session repository.
//!
//! Compile-time verified SQL via `sqlx::query_as!`.

use chrono::{DateTime, Utc};
use sqlx::PgPool;

use crate::db::models::DbSession;
use crate::domain::Session;
use crate::error::{Error, Result};
use lib_protocol::identifiers::{ClientId, IdUuid, SessionId, TenantId, UserId};

pub struct SessionRepo;

impl SessionRepo {
    /// Find one session by id.
    pub async fn find_by_id(pool: &PgPool, id: SessionId) -> Result<Option<Session>> {
        let row = sqlx::query_as!(
            DbSession,
            r#"
            SELECT
                id,
                tenant_id,
                user_id,
                client_id,
                refresh_hash as "refresh_hash!: [u8; 32]",
                region,
                trust_level,
                flags,
                perms as "perms!: [u8; 16]",
                ip_address,
                user_agent,
                rotation_count,
                is_revoked,
                expires_at,
                last_activity,
                created_at,
                updated_at
            FROM sessions
            WHERE id = $1
            "#,
            id.as_uuid(),
        )
        .fetch_optional(pool)
        .await?;

        Ok(row.map(Into::into))
    }

    /// Find the most recent active session for a user in a tenant.
    pub async fn find_latest_active_for_user(
        pool: &PgPool,
        user_id: UserId,
        tenant_id: TenantId,
    ) -> Result<Option<Session>> {
        let row = sqlx::query_as!(
            DbSession,
            r#"
            SELECT
                id,
                tenant_id,
                user_id,
                client_id,
                refresh_hash as "refresh_hash!: [u8; 32]",
                region,
                trust_level,
                flags,
                perms as "perms!: [u8; 16]",
                ip_address,
                user_agent,
                rotation_count,
                is_revoked,
                expires_at,
                last_activity,
                created_at,
                updated_at
            FROM sessions
            WHERE user_id = $1
              AND tenant_id = $2
              AND NOT is_revoked
              AND expires_at > now()
            ORDER BY last_activity DESC
            LIMIT 1
            "#,
            user_id.as_uuid(),
            tenant_id.as_u32() as i64,
        )
        .fetch_optional(pool)
        .await?;

        Ok(row.map(Into::into))
    }

    /// List all active sessions of a user across all tenants.
    pub async fn list_active_for_user(pool: &PgPool, user_id: UserId) -> Result<Vec<Session>> {
        let rows = sqlx::query_as!(
            DbSession,
            r#"
            SELECT
                id,
                tenant_id,
                user_id,
                client_id,
                refresh_hash as "refresh_hash!: [u8; 32]",
                region,
                trust_level,
                flags,
                perms as "perms!: [u8; 16]",
                ip_address,
                user_agent,
                rotation_count,
                is_revoked,
                expires_at,
                last_activity,
                created_at,
                updated_at
            FROM sessions
            WHERE user_id = $1
              AND NOT is_revoked
              AND expires_at > now()
            ORDER BY last_activity DESC
            "#,
            user_id.as_uuid(),
        )
        .fetch_all(pool)
        .await?;

        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// List all active sessions for a client.
    pub async fn list_active_for_client(
        pool: &PgPool,
        client_id: ClientId,
    ) -> Result<Vec<Session>> {
        let rows = sqlx::query_as!(
            DbSession,
            r#"
            SELECT
                id,
                tenant_id,
                user_id,
                client_id,
                refresh_hash as "refresh_hash!: [u8; 32]",
                region,
                trust_level,
                flags,
                perms as "perms!: [u8; 16]",
                ip_address,
                user_agent,
                rotation_count,
                is_revoked,
                expires_at,
                last_activity,
                created_at,
                updated_at
            FROM sessions
            WHERE client_id = $1
              AND NOT is_revoked
              AND expires_at > now()
            ORDER BY last_activity DESC
            "#,
            client_id.as_uuid(),
        )
        .fetch_all(pool)
        .await?;

        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Insert a new session.
    pub async fn insert(pool: &PgPool, session: &Session) -> Result<()> {
        let user_uuid = session.user_id.map(|u| u.as_uuid());

        sqlx::query!(
            r#"
            INSERT INTO sessions
                (id, tenant_id, user_id, client_id, refresh_hash,
                 region, trust_level, flags, perms,
                 ip_address, user_agent, rotation_count, is_revoked,
                 expires_at, last_activity)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)
            "#,
            session.id.as_uuid(),
            session.tenant_id.as_u32() as i64,
            user_uuid,
            session.client_id.as_uuid(),
            &session.refresh_hash[..],
            session.region as i16,
            session.trust_level as i16,
            session.flags.0 as i32,
            &session.perms.to_bytes()[..],
            session.ip_address.as_deref(),
            session.user_agent.as_deref(),
            session.rotation_count as i32,
            session.is_revoked,
            session.expires_at,
            session.last_activity,
        )
        .execute(pool)
        .await?;

        Ok(())
    }

    /// Rotate refresh hash and bump rotation count.
    pub async fn rotate_refresh(
        pool: &PgPool,
        id: SessionId,
        new_refresh_hash: [u8; 32],
    ) -> Result<()> {
        let res = sqlx::query!(
            r#"
            UPDATE sessions
            SET refresh_hash = $1,
                rotation_count = rotation_count + 1,
                last_activity = now()
            WHERE id = $2
            "#,
            &new_refresh_hash[..],
            id.as_uuid(),
        )
        .execute(pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(Error::NotFound("session".into()));
        }

        Ok(())
    }

    /// Bump `last_activity` to now.
    pub async fn touch(pool: &PgPool, id: SessionId) -> Result<()> {
        sqlx::query!(
            "UPDATE sessions SET last_activity = now() WHERE id = $1",
            id.as_uuid(),
        )
        .execute(pool)
        .await?;

        Ok(())
    }

    /// Revoke a single session.
    pub async fn revoke(pool: &PgPool, id: SessionId) -> Result<()> {
        let res = sqlx::query!(
            r#"
            UPDATE sessions
            SET is_revoked = TRUE, expires_at = now()
            WHERE id = $1
            "#,
            id.as_uuid(),
        )
        .execute(pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(Error::NotFound("session".into()));
        }

        Ok(())
    }

    /// Revoke every active session of a user, optionally keeping one.
    pub async fn revoke_all_for_user_except(
        pool: &PgPool,
        user_id: UserId,
        keep: Option<SessionId>,
    ) -> Result<u64> {
        let res = match keep {
            Some(sid) => {
                sqlx::query!(
                    r#"
                UPDATE sessions
                SET is_revoked = TRUE, expires_at = now()
                WHERE user_id = $1 AND id <> $2 AND NOT is_revoked
                "#,
                    user_id.as_uuid(),
                    sid.as_uuid(),
                )
                .execute(pool)
                .await?
            }

            None => {
                sqlx::query!(
                    r#"
                UPDATE sessions
                SET is_revoked = TRUE, expires_at = now()
                WHERE user_id = $1 AND NOT is_revoked
                "#,
                    user_id.as_uuid(),
                )
                .execute(pool)
                .await?
            }
        };

        Ok(res.rows_affected())
    }

    /// Delete sessions that already expired before `cutoff`.
    /// Intended for a periodic GC job.
    pub async fn delete_expired_before(pool: &PgPool, cutoff: DateTime<Utc>) -> Result<u64> {
        let res = sqlx::query!("DELETE FROM sessions WHERE expires_at < $1", cutoff,)
            .execute(pool)
            .await?;

        Ok(res.rows_affected())
    }
}
