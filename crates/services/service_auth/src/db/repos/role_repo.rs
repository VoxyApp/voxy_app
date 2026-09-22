//! Role repository.
//!
//! Compile-time verified SQL via `sqlx::query_as!`.

use sqlx::PgPool;

use crate::db::models::DbRole;
use crate::domain::Role;
use crate::error::{Error, Result};
use lib_protocol::identifiers::{IdUuid, TenantId, UserId};

pub struct RoleRepo;

impl RoleRepo {
    /// Find one role by (tenant, title).
    pub async fn find_by_title(
        pool: &PgPool,
        tenant_id: TenantId,
        title: &str,
    ) -> Result<Option<Role>> {
        let row = sqlx::query_as!(
            DbRole,
            r#"
            SELECT
                tenant_id,
                title,
                description,
                perms as "perms!: [u8; 16]",
                created_by,
                created_at,
                updated_by,
                updated_at
            FROM roles
            WHERE tenant_id = $1 AND title = $2
            "#,
            tenant_id.as_u32() as i64,
            title,
        )
        .fetch_optional(pool)
        .await?;

        Ok(row.map(Into::into))
    }

    /// Find multiple roles by titles (for perms aggregation).
    pub async fn find_by_titles(
        pool: &PgPool,
        tenant_id: TenantId,
        titles: &[String],
    ) -> Result<Vec<Role>> {
        if titles.is_empty() {
            return Ok(Vec::new());
        }

        let rows = sqlx::query_as!(
            DbRole,
            r#"
            SELECT
                tenant_id,
                title,
                description,
                perms as "perms!: [u8; 16]",
                created_by,
                created_at,
                updated_by,
                updated_at
            FROM roles
            WHERE tenant_id = $1 AND title = ANY($2)
            "#,
            tenant_id.as_u32() as i64,
            titles,
        )
        .fetch_all(pool)
        .await?;

        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// List all roles of a tenant.
    pub async fn list_by_tenant(pool: &PgPool, tenant_id: TenantId) -> Result<Vec<Role>> {
        let rows = sqlx::query_as!(
            DbRole,
            r#"
            SELECT
                tenant_id,
                title,
                description,
                perms as "perms!: [u8; 16]",
                created_by,
                created_at,
                updated_by,
                updated_at
            FROM roles
            WHERE tenant_id = $1
            ORDER BY title
            "#,
            tenant_id.as_u32() as i64,
        )
        .fetch_all(pool)
        .await?;

        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Insert a new role. `updated_by` / `updated_at` stay NULL.
    pub async fn insert(pool: &PgPool, role: &Role) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO roles
                (tenant_id, title, description, perms, created_by)
            VALUES ($1, $2, $3, $4, $5)
            "#,
            role.tenant_id.as_u32() as i64,
            &role.title,
            role.description.as_deref(),
            &role.perms.to_bytes()[..],
            role.created_by.as_uuid(),
        )
        .execute(pool)
        .await?;

        Ok(())
    }

    /// Update permissions and stamp `updated_at` / `updated_by`.
    pub async fn update_perms(
        pool: &PgPool,
        tenant_id: TenantId,
        title: &str,
        perms: [u8; 16],
        updated_by: UserId,
    ) -> Result<()> {
        let res = sqlx::query!(
            r#"
            UPDATE roles
            SET perms = $1, updated_by = $2, updated_at = now()
            WHERE tenant_id = $3 AND title = $4
            "#,
            &perms[..],
            updated_by.as_uuid(),
            tenant_id.as_u32() as i64,
            title,
        )
        .execute(pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(Error::NotFound("role".into()));
        }
        Ok(())
    }

    /// Update description and stamp `updated_at` / `updated_by`.
    pub async fn update_description(
        pool: &PgPool,
        tenant_id: TenantId,
        title: &str,
        description: Option<&str>,
        updated_by: UserId,
    ) -> Result<()> {
        let res = sqlx::query!(
            r#"
            UPDATE roles
            SET description = $1, updated_by = $2, updated_at = now()
            WHERE tenant_id = $3 AND title = $4
            "#,
            description,
            updated_by.as_uuid(),
            tenant_id.as_u32() as i64,
            title,
        )
        .execute(pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(Error::NotFound("role".into()));
        }
        Ok(())
    }

    /// Delete a role.
    pub async fn delete(pool: &PgPool, tenant_id: TenantId, title: &str) -> Result<()> {
        let res = sqlx::query!(
            "DELETE FROM roles WHERE tenant_id = $1 AND title = $2",
            tenant_id.as_u32() as i64,
            title,
        )
        .execute(pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(Error::NotFound("role".into()));
        }
        Ok(())
    }
}
