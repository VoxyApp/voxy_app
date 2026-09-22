//! User repository.
//!
//! Compile-time verified SQL via `sqlx::query_as!`.

use sqlx::PgPool;

use crate::db::models::DbUser;
use crate::domain::User;
use crate::error::{Error, Result};
use lib_protocol::identifiers::{IdUuid, TenantId, UserId};
use lib_protocol::uuid;

pub struct UserRepo;

impl UserRepo {
    /// Find one user by (tenant, username). Excludes soft-deleted.
    pub async fn find_by_username(
        pool: &PgPool,
        tenant_id: TenantId,
        username: &str,
    ) -> Result<Option<User>> {
        let row = sqlx::query_as!(
            DbUser,
            r#"
            SELECT
                id,
                tenant_id,
                username,
                emails,
                pwd_hash,
                pwd_salt,
                roles,
                region,
                trust_level,
                flags,
                is_active,
                is_deleted,
                created_at,
                updated_at,
                deleted_at,
                deleted_by
            FROM users
            WHERE tenant_id = $1 AND username = $2 AND NOT is_deleted
            LIMIT 1
            "#,
            tenant_id.as_u32() as i64,
            username,
        )
        .fetch_optional(pool)
        .await?;

        Ok(row.map(Into::into))
    }

    /// Find one user by global id (UUID is unique across tenants).
    pub async fn find_by_id(pool: &PgPool, id: UserId) -> Result<Option<User>> {
        let row = sqlx::query_as!(
            DbUser,
            r#"
            SELECT
                id,
                tenant_id,
                username,
                emails,
                pwd_hash,
                pwd_salt,
                roles,
                region,
                trust_level,
                flags,
                is_active,
                is_deleted,
                created_at,
                updated_at,
                deleted_at,
                deleted_by
            FROM users
            WHERE id = $1 AND NOT is_deleted
            "#,
            id.as_uuid(),
        )
        .fetch_optional(pool)
        .await?;

        Ok(row.map(Into::into))
    }

    /// Find user by id, constrained to a tenant.
    pub async fn find_by_id_and_tenant(
        pool: &PgPool,
        id: UserId,
        tenant_id: TenantId,
    ) -> Result<Option<User>> {
        let row = sqlx::query_as!(
            DbUser,
            r#"
            SELECT
                id,
                tenant_id,
                username,
                emails,
                pwd_hash,
                pwd_salt,
                roles,
                region,
                trust_level,
                flags,
                is_active,
                is_deleted,
                created_at,
                updated_at,
                deleted_at,
                deleted_by
            FROM users
            WHERE id = $1 AND tenant_id = $2 AND NOT is_deleted
            LIMIT 1
            "#,
            id.as_uuid(),
            tenant_id.as_u32() as i64,
        )
        .fetch_optional(pool)
        .await?;

        Ok(row.map(Into::into))
    }

    /// List all users of a tenant.
    pub async fn list_by_tenant(pool: &PgPool, tenant_id: TenantId) -> Result<Vec<User>> {
        let rows = sqlx::query_as!(
            DbUser,
            r#"
            SELECT
                id,
                tenant_id,
                username,
                emails,
                pwd_hash,
                pwd_salt,
                roles,
                region,
                trust_level,
                flags,
                is_active,
                is_deleted,
                created_at,
                updated_at,
                deleted_at,
                deleted_by
            FROM users
            WHERE tenant_id = $1 AND NOT is_deleted
            ORDER BY username
            "#,
            tenant_id.as_u32() as i64,
        )
        .fetch_all(pool)
        .await?;

        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Insert a new user.
    pub async fn insert(pool: &PgPool, user: &User) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO users
                (id, tenant_id, username, emails, pwd_hash, pwd_salt, roles,
                 region, trust_level, flags, is_active, is_deleted)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)
            "#,
            user.id.as_uuid(),
            user.tenant_id.as_u32() as i64,
            &user.username,
            &user.emails,
            user.pwd_hash.as_deref(),
            user.pwd_salt,
            &user.roles,
            user.region as i16,
            user.trust_level as i16,
            user.flags.0 as i32,
            user.is_active,
            user.is_deleted,
        )
        .execute(pool)
        .await?;

        Ok(())
    }

    /// Update password hash and salt.
    pub async fn update_password(
        pool: &PgPool,
        id: UserId,
        pwd_hash: &str,
        pwd_salt: Option<uuid::Uuid>,
    ) -> Result<()> {
        let res = sqlx::query!(
            r#"
            UPDATE users
            SET pwd_hash = $1, pwd_salt = $2, updated_at = now()
            WHERE id = $3
            "#,
            pwd_hash,
            pwd_salt,
            id.as_uuid(),
        )
        .execute(pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(Error::NotFound("user".into()));
        }
        Ok(())
    }

    /// Set active flag.
    pub async fn set_active(pool: &PgPool, id: UserId, is_active: bool) -> Result<()> {
        let res = sqlx::query!(
            r#"
            UPDATE users
            SET is_active = $1, updated_at = now()
            WHERE id = $2
            "#,
            is_active,
            id.as_uuid(),
        )
        .execute(pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(Error::NotFound("user".into()));
        }
        Ok(())
    }

    /// Soft-delete a user.
    pub async fn soft_delete(pool: &PgPool, id: UserId, by: UserId) -> Result<()> {
        let res = sqlx::query!(
            r#"
            UPDATE users
            SET is_deleted = TRUE,
                deleted_at = now(),
                deleted_by = $1,
                updated_at = now()
            WHERE id = $2
            "#,
            by.as_uuid(),
            id.as_uuid(),
        )
        .execute(pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(Error::NotFound("user".into()));
        }
        Ok(())
    }
}
