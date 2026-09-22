//! Tenant repository.
//!
//! Compile-time verified SQL via `sqlx::query_as!`.

use sqlx::PgPool;

use crate::db::models::DbTenant;
use crate::domain::Tenant;
use crate::error::{Error, Result};
use lib_protocol::identifiers::{IdUuid, TenantId, UserId};
use lib_protocol::uuid;

pub struct TenantRepo;

impl TenantRepo {
    /// Find one tenant by id.
    pub async fn find_by_id(pool: &PgPool, id: TenantId) -> Result<Option<Tenant>> {
        let row = sqlx::query_as!(
            DbTenant,
            r#"
            SELECT
                id,
                subdomain,
                name,
                owner_id,
                is_deleted,
                created_at,
                updated_at
            FROM tenants
            WHERE id = $1
            "#,
            id.as_u32() as i64,
        )
        .fetch_optional(pool)
        .await?;

        Ok(row.map(Into::into))
    }

    /// Find one tenant by subdomain. Excludes soft-deleted.
    pub async fn find_by_subdomain(pool: &PgPool, subdomain: &str) -> Result<Option<Tenant>> {
        let row = sqlx::query_as!(
            DbTenant,
            r#"
            SELECT
                id,
                subdomain,
                name,
                owner_id,
                is_deleted,
                created_at,
                updated_at
            FROM tenants
            WHERE subdomain = $1 AND NOT is_deleted
            LIMIT 1
            "#,
            subdomain,
        )
        .fetch_optional(pool)
        .await?;

        Ok(row.map(Into::into))
    }

    /// List all non-deleted tenants.
    pub async fn list_active(pool: &PgPool) -> Result<Vec<Tenant>> {
        let rows = sqlx::query_as!(
            DbTenant,
            r#"
            SELECT
                id,
                subdomain,
                name,
                owner_id,
                is_deleted,
                created_at,
                updated_at
            FROM tenants
            WHERE NOT is_deleted
            ORDER BY id
            "#,
        )
        .fetch_all(pool)
        .await?;

        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Insert a new tenant, returning its generated id.
    pub async fn insert(
        pool: &PgPool,
        subdomain: &str,
        name: &str,
        owner_id: Option<uuid::Uuid>,
    ) -> Result<TenantId> {
        let rec = sqlx::query!(
            r#"
            INSERT INTO tenants (subdomain, name, owner_id)
            VALUES ($1, $2, $3)
            RETURNING id
            "#,
            subdomain,
            name,
            owner_id,
        )
        .fetch_one(pool)
        .await?;

        Ok(TenantId::new(rec.id as u32))
    }

    /// Update name and owner, mark updated_at.
    pub async fn update_meta(
        pool: &PgPool,
        id: TenantId,
        name: &str,
        owner_id: Option<UserId>,
    ) -> Result<()> {
        let owner_uuid = owner_id.map(|u| u.as_uuid());

        let res = sqlx::query!(
            r#"
            UPDATE tenants
            SET name = $1, owner_id = $2, updated_at = now()
            WHERE id = $3
            "#,
            name,
            owner_uuid,
            id.as_u32() as i64,
        )
        .execute(pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(Error::NotFound("tenant".into()));
        }
        Ok(())
    }

    /// Soft-delete a tenant.
    pub async fn soft_delete(pool: &PgPool, id: TenantId) -> Result<()> {
        let res = sqlx::query!(
            r#"
            UPDATE tenants
            SET is_deleted = TRUE, updated_at = now()
            WHERE id = $1
            "#,
            id.as_u32() as i64,
        )
        .execute(pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(Error::NotFound("tenant".into()));
        }
        Ok(())
    }
}
