//! OAuth2 client service — validates clients and their secrets.
//!
//! Two public flows:
//! - `/authorize` — resolve by id + whitelisted redirect_uri.
//! - `/token`     — resolve by id + (optional) client_secret.
//!
//! Both flows enforce `is_active`. Token flow also enforces secret rules
//! for public vs private clients.

use std::sync::Arc;

use axum::body::Bytes;
use lib_protocol::uuid;
use sqlx::PgPool;

use crate::db::repos::ClientRepo;
use crate::domain::Client;
use crate::error::{Error, Result};
use grapple_pwd::{ContentToHash, Hasher, SchemeStatus};
use lib_auth::errors::{AuthorizeError, NotFoundError, TokenError};
use lib_protocol::identifiers::{ClientId, IdUuid, TenantId};

pub struct ClientService {
    pool: PgPool,
    hasher: Arc<Hasher>,
}

impl ClientService {
    pub fn new(pool: PgPool, hasher: Arc<Hasher>) -> Self {
        Self { pool, hasher }
    }

    // -----------------------------------------------------------------
    // /authorize
    // -----------------------------------------------------------------

    /// Validate a client for the authorization endpoint.
    ///
    /// Checks:
    /// - client exists in `(tenant, id)`
    /// - `is_active == true`
    /// - `redirect_uri` is in the whitelist
    ///
    /// Does **not** check the secret — at this stage the user hasn't logged
    /// in yet; we're only confirming the client is allowed to start a flow.
    pub async fn validate_for_authorize(
        &self,
        client_id: ClientId,
        tenant_id: TenantId,
        redirect_uri: &str,
    ) -> Result<Client> {
        let client = ClientRepo::find_by_id(&self.pool, client_id, tenant_id)
            .await?
            .ok_or_else(|| Error::Auth(NotFoundError::Client.into()))?;

        if !client.is_active {
            return Err(Error::Auth(AuthorizeError::ClientIsDeactivated.into()));
        }

        if !client.allows_redirect_uri(redirect_uri) {
            return Err(Error::Auth(AuthorizeError::RedirectUriNotAllowed.into()));
        }

        Ok(client)
    }

    // -----------------------------------------------------------------
    // /token
    // -----------------------------------------------------------------

    /// Validate a client for the token endpoint.
    ///
    /// Rules:
    /// - client exists in `(tenant, id)`
    /// - `is_active == true`
    /// - **private** client (`is_private == true`): `client_secret` required
    ///   and must match the stored hash.
    /// - **public** client (`is_private == false`): `client_secret` must be
    ///   `None`. If a public client presents a secret, that's a misconfiguration
    ///   → reject with `TokenError::ClientNotPrivate`.
    ///
    /// On `SchemeStatus::Outdated`, the secret is rehashed and the DB is updated
    /// transparently (schema migration).
    pub async fn validate_for_token(
        &self,
        client_id: ClientId,
        tenant_id: TenantId,
        client_secret: Option<&[u8]>,
    ) -> Result<Client> {
        let client = ClientRepo::find_by_id(&self.pool, client_id, tenant_id)
            .await?
            .ok_or_else(|| Error::Auth(NotFoundError::Client.into()))?;

        if !client.is_active {
            return Err(Error::Auth(TokenError::ClientDeactivated.into()));
        }

        match (client.is_private, client_secret) {
            // Private client, no secret given → reject
            (true, None) => {
                return Err(Error::Auth(TokenError::ClientSecretNotSet.into()));
            }

            // Public client, secret given → reject (misconfiguration)
            (false, Some(_)) => {
                return Err(Error::Auth(TokenError::ClientNotPrivate.into()));
            }

            // Public client, no secret → OK
            (false, None) => {}

            // Private client, secret given → verify
            (true, Some(secret)) => {
                let stored = client
                    .secret_hash
                    .as_deref()
                    .ok_or_else(|| Error::Auth(TokenError::ClientSecretNotSet.into()))?
                    .to_string();

                let status = self
                    .hasher
                    .validate(
                        ContentToHash {
                            content: Bytes::copy_from_slice(secret),
                            salt: client.secret_salt,
                        },
                        &stored,
                    )
                    .await
                    .map_err(|_| Error::Auth(TokenError::ClientSecretNotSet.into()))?;

                if matches!(status, SchemeStatus::Outdated) {
                    // Rehash with current scheme and update DB.
                    let (new_hash, new_salt) = self.hash_new_secret(secret).await?;
                    ClientRepo::update_secret(
                        &self.pool,
                        client.id,
                        &new_hash,
                        new_salt,
                        // `updated_by` — the client itself is acting; use its
                        // developer_id or a sentinel. For now we use the
                        // developer_id; fall back to a nil UUID.
                        client
                            .developer_id
                            .unwrap_or_else(|| lib_protocol::identifiers::UserId::from_u128(0)),
                    )
                    .await?;
                }
            }
        }

        Ok(client)
    }

    // -----------------------------------------------------------------
    // Admin helper: hash a new secret for storage
    // -----------------------------------------------------------------

    /// Hash a fresh secret and return `(hash, salt)` ready for storage.
    ///
    /// For schemes that don't require a separate salt (e.g. argon2id), `salt`
    /// is `None`.
    pub async fn hash_new_secret(&self, secret: &[u8]) -> Result<(String, Option<uuid::Uuid>)> {
        let content = ContentToHash::with_random_salt(Bytes::copy_from_slice(secret));
        let salt = content.salt;

        let hashed = self.hasher.hash(content).await?;

        let requires_salt = self.hasher.requires_salt().unwrap_or(false);
        let salt = if requires_salt { salt } else { None };

        Ok((hashed, salt))
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    // Integration tests require a live DB and are exercised via
    // `db::bench::test_client_service`. Pure logic tests below.

    use super::*;
    use chrono::Utc;
    use lib_protocol::PermMask;
    use lib_protocol::identifiers::{ClientId, IdUuid, TenantId, UserId};

    fn sample_client(id: ClientId, tenant: TenantId, is_private: bool) -> Client {
        Client {
            id,
            tenant_id: tenant,
            app_name: "sample".into(),
            description: None,
            base_url: None,
            website_url: None,
            redirect_uris: vec!["https://app.example/cb".into()],
            allowed_subdomains: vec![],
            secret_hash: None,
            secret_salt: None,
            is_private,
            require_consent: false,
            is_active: true,
            perms: PermMask::none(),
            developer_id: Some(UserId::now_v7()),
            created_by: UserId::now_v7(),
            created_at: Utc::now(),
            updated_by: None,
            updated_at: None,
        }
    }

    #[test]
    fn allows_redirect_uri_works() {
        let c = sample_client(ClientId::now_v7(), TenantId::new(1), false);
        assert!(c.allows_redirect_uri("https://app.example/cb"));
        assert!(!c.allows_redirect_uri("https://evil.example/cb"));
    }
}

pub async fn test_flow(pool: &PgPool) -> Result<()> {
    use std::sync::Arc;

    use chrono::Utc;
    use grapple_pwd::Hasher;
    use lib_protocol::PermMask;
    use lib_protocol::identifiers::{ClientId, IdUuid, TenantId, UserId};

    use crate::db::repos::{ClientRepo, TenantRepo};
    use crate::domain::Client;
    use crate::services::ClientService;

    let hasher = Arc::new(Hasher::new("argon2id", "client_secret"));
    let svc = ClientService::new(pool.clone(), hasher.clone());

    // -----------------------------------------------------------------
    // Cleanup: drop leftovers from previous runs
    // -----------------------------------------------------------------
    // Delete clients first (FK to tenants), then the tenants themselves.
    // `ON DELETE CASCADE` isn't declared in the schema, so we delete by
    // the subdomain pattern `client-svc-test%` for idempotency.
    sqlx::query!(
        r#"
            DELETE FROM clients
            WHERE tenant_id IN (
                SELECT id FROM tenants WHERE subdomain LIKE 'client-svc-test%'
            )
            "#
    )
    .execute(pool)
    .await?;

    sqlx::query!(r#"DELETE FROM tenants WHERE subdomain LIKE 'client-svc-test%'"#)
        .execute(pool)
        .await?;

    // ---- setup ----
    let tenant_id = TenantRepo::insert(pool, "client-svc-test", "Client Svc Test", None).await?;

    // Public client
    let public_id = ClientId::now_v7();
    let public = Client {
        id: public_id,
        tenant_id,
        app_name: "Public App".into(),
        description: None,
        base_url: None,
        website_url: None,
        redirect_uris: vec!["https://public.example/cb".into()],
        allowed_subdomains: vec![],
        secret_hash: None,
        secret_salt: None,
        is_private: false,
        require_consent: false,
        is_active: true,
        perms: PermMask::none(),
        developer_id: None,
        created_by: UserId::now_v7(),
        created_at: Utc::now(),
        updated_by: None,
        updated_at: None,
    };
    ClientRepo::insert(pool, &public).await?;

    // Private client
    let private_id = ClientId::now_v7();
    let secret = b"super-secret-value-1234567890";
    let (hash, salt) = svc.hash_new_secret(secret).await?;
    let private = Client {
        id: private_id,
        tenant_id,
        app_name: "Private App".into(),
        description: None,
        base_url: None,
        website_url: None,
        redirect_uris: vec!["https://private.example/cb".into()],
        allowed_subdomains: vec![],
        secret_hash: Some(hash),
        secret_salt: salt,
        is_private: true,
        require_consent: true,
        is_active: true,
        perms: PermMask::none(),
        developer_id: None,
        created_by: UserId::now_v7(),
        created_at: Utc::now(),
        updated_by: None,
        updated_at: None,
    };
    ClientRepo::insert(pool, &private).await?;

    // ---- /authorize ----
    // Valid redirect_uri
    let c = svc
        .validate_for_authorize(public_id, tenant_id, "https://public.example/cb")
        .await?;
    assert_eq!(c.id, public_id);

    // Bad redirect_uri
    let err = svc
        .validate_for_authorize(public_id, tenant_id, "https://evil.example/cb")
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        Error::Auth(lib_auth::Error::Authorize(
            AuthorizeError::RedirectUriNotAllowed
        ))
    ));

    // Unknown client
    let err = svc
        .validate_for_authorize(ClientId::now_v7(), tenant_id, "https://public.example/cb")
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        Error::Auth(lib_auth::Error::NotFound(NotFoundError::Client))
    ));

    // ---- /token ----
    // Public client, no secret → OK
    svc.validate_for_token(public_id, tenant_id, None).await?;

    // Public client, secret given → reject
    let err = svc
        .validate_for_token(public_id, tenant_id, Some(b"whatever"))
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        Error::Auth(lib_auth::Error::Token(TokenError::ClientNotPrivate))
    ));

    // Private client, no secret → reject
    let err = svc
        .validate_for_token(private_id, tenant_id, None)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        Error::Auth(lib_auth::Error::Token(TokenError::ClientSecretNotSet))
    ));

    // Private client, wrong secret → reject
    let err = svc
        .validate_for_token(private_id, tenant_id, Some(b"wrong"))
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        Error::Auth(lib_auth::Error::Token(TokenError::ClientSecretNotSet))
    ));

    // Private client, correct secret → OK
    svc.validate_for_token(private_id, tenant_id, Some(secret))
        .await?;

    tracing::info!("✅ test_client_service passed");
    Ok(())
}
