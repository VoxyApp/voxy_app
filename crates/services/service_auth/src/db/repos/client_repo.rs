//! OAuth2 client repository.
//!
//! Compile-time verified SQL via `sqlx::query_as!`.

use sqlx::PgPool;

use crate::db::models::DbClient;
use crate::domain::Client;
use crate::error::{Error, Result};
use lib_protocol::identifiers::{ClientId, IdUuid, TenantId, UserId};
use lib_protocol::uuid;

pub struct ClientRepo;

impl ClientRepo {
    /// Find a client by id, scoped to a tenant.
    pub async fn find_by_id(
        pool: &PgPool,
        id: ClientId,
        tenant_id: TenantId,
    ) -> Result<Option<Client>> {
        let row = sqlx::query_as!(
            DbClient,
            r#"
            SELECT
                id,
                tenant_id,
                app_name,
                description,
                base_url,
                website_url,
                redirect_uris,
                allowed_subdomains,
                perms as "perms!: [u8; 16]",
                secret_hash,
                secret_salt,
                is_private,
                require_consent,
                is_active,
                developer_id,
                created_by,
                created_at,
                updated_by,
                updated_at
            FROM clients
            WHERE id = $1 AND tenant_id = $2
            "#,
            id.as_uuid(),
            tenant_id.as_u32() as i64,
        )
        .fetch_optional(pool)
        .await?;

        Ok(row.map(Into::into))
    }

    /// List active clients of a tenant.
    pub async fn list_active_by_tenant(pool: &PgPool, tenant_id: TenantId) -> Result<Vec<Client>> {
        let rows = sqlx::query_as!(
            DbClient,
            r#"
            SELECT
                id,
                tenant_id,
                app_name,
                description,
                base_url,
                website_url,
                redirect_uris,
                allowed_subdomains,
                perms as "perms!: [u8; 16]",
                secret_hash,
                secret_salt,
                is_private,
                require_consent,
                is_active,
                developer_id,
                created_by,
                created_at,
                updated_by,
                updated_at
            FROM clients
            WHERE tenant_id = $1 AND is_active
            ORDER BY app_name
            "#,
            tenant_id.as_u32() as i64,
        )
        .fetch_all(pool)
        .await?;

        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Find a client by id across all tenants (admin tools, tests).
    /// Prefer `find_by_id` with explicit tenant for request-path lookups.
    pub async fn find_by_id_any_tenant(pool: &PgPool, id: ClientId) -> Result<Option<Client>> {
        let row = sqlx::query_as!(
            DbClient,
            r#"
            SELECT
                id,
                tenant_id,
                app_name,
                description,
                base_url,
                website_url,
                redirect_uris,
                allowed_subdomains,
                perms as "perms!: [u8; 16]",
                secret_hash,
                secret_salt,
                is_private,
                require_consent,
                is_active,
                developer_id,
                created_by,
                created_at,
                updated_by,
                updated_at
            FROM clients
            WHERE id = $1
            "#,
            id.as_uuid(),
        )
        .fetch_optional(pool)
        .await?;

        Ok(row.map(Into::into))
    }

    /// Insert a new client. `updated_by` / `updated_at` stay NULL.
    pub async fn insert(pool: &PgPool, client: &Client) -> Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO clients
                (id, tenant_id, app_name, description, base_url, website_url,
                 redirect_uris, allowed_subdomains, perms, secret_hash, secret_salt,
                 is_private, require_consent, is_active, developer_id, created_by)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)
            "#,
            client.id.as_uuid(),
            client.tenant_id.as_u32() as i64,
            &client.app_name,
            client.description.as_deref(),
            client.base_url.as_deref(),
            client.website_url.as_deref(),
            &client.redirect_uris,
            &client.allowed_subdomains,
            &client.perms.to_bytes()[..],
            client.secret_hash.as_deref(),
            client.secret_salt,
            client.is_private,
            client.require_consent,
            client.is_active,
            client.developer_id.map(|u| u.as_uuid()),
            client.created_by.as_uuid(),
        )
        .execute(pool)
        .await?;

        Ok(())
    }

    /// Update secret hash + salt after rotation.
    pub async fn update_secret(
        pool: &PgPool,
        id: ClientId,
        secret_hash: &str,
        secret_salt: Option<uuid::Uuid>,
        updated_by: UserId,
    ) -> Result<()> {
        let res = sqlx::query!(
            r#"
            UPDATE clients
            SET secret_hash = $1, secret_salt = $2,
                updated_by = $3, updated_at = now()
            WHERE id = $4
            "#,
            secret_hash,
            secret_salt,
            updated_by.as_uuid(),
            id.as_uuid(),
        )
        .execute(pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(Error::NotFound("client".into()));
        }
        Ok(())
    }

    /// Activate / deactivate a client.
    pub async fn set_active(
        pool: &PgPool,
        id: ClientId,
        is_active: bool,
        updated_by: UserId,
    ) -> Result<()> {
        let res = sqlx::query!(
            r#"
            UPDATE clients
            SET is_active = $1, updated_by = $2, updated_at = now()
            WHERE id = $3
            "#,
            is_active,
            updated_by.as_uuid(),
            id.as_uuid(),
        )
        .execute(pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(Error::NotFound("client".into()));
        }
        Ok(())
    }

    /// Update the redirect URI whitelist.
    pub async fn update_redirect_uris(
        pool: &PgPool,
        id: ClientId,
        redirect_uris: &[String],
        updated_by: UserId,
    ) -> Result<()> {
        let res = sqlx::query!(
            r#"
            UPDATE clients
            SET redirect_uris = $1, updated_by = $2, updated_at = now()
            WHERE id = $3
            "#,
            redirect_uris,
            updated_by.as_uuid(),
            id.as_uuid(),
        )
        .execute(pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(Error::NotFound("client".into()));
        }
        Ok(())
    }

    /// Update the allowed subdomains whitelist.
    pub async fn update_allowed_subdomains(
        pool: &PgPool,
        id: ClientId,
        allowed_subdomains: &[String],
        updated_by: UserId,
    ) -> Result<()> {
        let res = sqlx::query!(
            r#"
            UPDATE clients
            SET allowed_subdomains = $1, updated_by = $2, updated_at = now()
            WHERE id = $3
            "#,
            allowed_subdomains,
            updated_by.as_uuid(),
            id.as_uuid(),
        )
        .execute(pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(Error::NotFound("client".into()));
        }
        Ok(())
    }
}
