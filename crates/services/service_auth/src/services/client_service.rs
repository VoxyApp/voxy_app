use std::sync::Arc;

use axum::body::Bytes;
use lib_protocol::uuid;
use sqlx::PgPool;

use crate::db::models::client::{DbClientAuthorize, DbClientSecret, DbClientToken};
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

    pub async fn validate_for_authorize(
        &self,
        client_id: ClientId,
        tenant_id: TenantId,
        redirect_uri: &str,
    ) -> Result<DbClientAuthorize> {
        let client = DbClientAuthorize::find_by_pk(
            &self.pool,
            tenant_id.as_u32() as i64,
            client_id.as_uuid(),
        )
        .await?
        .ok_or_else(|| Error::Auth(NotFoundError::Client.into()))?;

        if !client.is_active {
            return Err(Error::Auth(AuthorizeError::ClientIsDeactivated.into()));
        }

        if !client.redirect_uris.iter().any(|u| u == redirect_uri) {
            return Err(Error::Auth(AuthorizeError::RedirectUriNotAllowed.into()));
        }

        Ok(client)
    }

    pub async fn validate_for_token(
        &self,
        client_id: ClientId,
        tenant_id: TenantId,
        client_secret: Option<&[u8]>,
    ) -> Result<DbClientToken> {
        let mut client =
            DbClientToken::find_by_pk(&self.pool, tenant_id.as_u32() as i64, client_id.as_uuid())
                .await?
                .ok_or_else(|| Error::Auth(NotFoundError::Client.into()))?;

        if !client.is_active {
            return Err(Error::Auth(TokenError::ClientDeactivated.into()));
        }

        match (client.is_private, client_secret) {
            (true, None) => {
                return Err(Error::Auth(TokenError::ClientSecretNotSet.into()));
            }
            (false, Some(_)) => {
                return Err(Error::Auth(TokenError::ClientNotPrivate.into()));
            }
            (false, None) => {}
            (true, Some(secret)) => {
                let stored = client
                    .secret_hash
                    .as_deref()
                    .ok_or_else(|| Error::Auth(TokenError::ClientSecretNotSet.into()))?;

                let status = self
                    .hasher
                    .validate(
                        ContentToHash {
                            content: Bytes::copy_from_slice(secret),
                            salt: client.secret_salt,
                        },
                        stored,
                    )
                    .await
                    .map_err(|_| Error::Auth(TokenError::ClientSecretNotSet.into()))?;

                if matches!(status, SchemeStatus::Outdated) {
                    let (new_hash, new_salt) = self.hash_new_secret(secret).await?;

                    let row = DbClientSecret {
                        tenant_id: client.tenant_id,
                        id: client.id,
                        secret_hash: Some(new_hash),
                        secret_salt: new_salt,
                    };
                    let updated = DbClientSecret::update(&self.pool, &row).await?;
                    if !updated {
                        return Err(Error::Auth(NotFoundError::Client.into()));
                    }

                    client.secret_hash = row.secret_hash;
                    client.secret_salt = row.secret_salt;
                }
            }
        }

        Ok(client)
    }

    pub async fn hash_new_secret(&self, secret: &[u8]) -> Result<(String, Option<uuid::Uuid>)> {
        let content = ContentToHash::with_random_salt(Bytes::copy_from_slice(secret));
        let salt = content.salt;

        let hashed = self.hasher.hash(content).await?;

        Ok((hashed, salt))
    }
}

#[cfg(test)]
mod tests {
    use lib_auth::errors::{AuthorizeError, TokenError};
    use lib_protocol::{
        PermMask,
        identifiers::{ClientId, IdUuid},
    };

    use super::ClientService;
    use crate::test_utils::*;

    // =============================================================
    // validate_for_authorize
    // =============================================================

    #[sqlx::test]
    async fn validate_for_authorize_ok(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client_with_perms(&pool, tenant, PermMask::from_bits(0b0011)).await;

        let svc = make_client_service(pool);
        let found = svc
            .validate_for_authorize(client, tenant, "https://example.com/cb")
            .await
            .unwrap();

        assert_eq!(found.id, client.as_uuid());
        assert!(PermMask::from_bytes(found.perms).has_all_mask(PermMask::from_bits(0b0011)));
    }

    #[sqlx::test]
    async fn validate_for_authorize_not_found(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let svc = make_client_service(pool);

        let err = svc
            .validate_for_authorize(ClientId::now_v7(), tenant, "https://example.com/cb")
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::NotFound(_))
        ));
    }

    #[sqlx::test]
    async fn validate_for_authorize_inactive(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;

        sqlx::query("UPDATE clients SET is_active = false WHERE tenant_id = $1 AND id = $2")
            .bind(tenant.as_u32() as i64)
            .bind(client.as_uuid())
            .execute(&pool)
            .await
            .unwrap();

        let svc = make_client_service(pool);
        let err = svc
            .validate_for_authorize(client, tenant, "https://example.com/cb")
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Authorize(
                AuthorizeError::ClientIsDeactivated
            ))
        ));
    }

    #[sqlx::test]
    async fn validate_for_authorize_redirect_not_allowed(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;

        let svc = make_client_service(pool);
        let err = svc
            .validate_for_authorize(client, tenant, "https://evil.com/cb")
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Authorize(
                AuthorizeError::RedirectUriNotAllowed
            ))
        ));
    }

    // =============================================================
    // validate_for_token
    // =============================================================

    #[sqlx::test]
    async fn validate_for_token_public_ok(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await; // is_private = false

        let svc = make_client_service(pool);
        let found = svc.validate_for_token(client, tenant, None).await.unwrap();

        assert_eq!(found.id, client.as_uuid());
    }

    #[sqlx::test]
    async fn validate_for_token_not_found(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let svc = make_client_service(pool);

        let err = svc
            .validate_for_token(ClientId::now_v7(), tenant, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::NotFound(_))
        ));
    }

    #[sqlx::test]
    async fn validate_for_token_inactive(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;

        sqlx::query("UPDATE clients SET is_active = false WHERE tenant_id = $1 AND id = $2")
            .bind(tenant.as_u32() as i64)
            .bind(client.as_uuid())
            .execute(&pool)
            .await
            .unwrap();

        let svc = make_client_service(pool);
        let err = svc
            .validate_for_token(client, tenant, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(TokenError::ClientDeactivated))
        ));
    }

    #[sqlx::test]
    async fn validate_for_token_private_no_secret_provided(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let (hash, salt) = hash_client_secret(b"a-secret-of-at-least-20").await;
        let client = make_private_client(&pool, tenant, hash, salt).await;

        let svc = make_client_service(pool);
        let err = svc
            .validate_for_token(client, tenant, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(TokenError::ClientSecretNotSet))
        ));
    }

    #[sqlx::test]
    async fn validate_for_token_public_secret_provided(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await; // public

        let svc = make_client_service(pool);
        let err = svc
            .validate_for_token(client, tenant, Some(b"some-secret-1234567890"))
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(TokenError::ClientNotPrivate))
        ));
    }

    #[sqlx::test]
    async fn validate_for_token_private_no_secret_hash_in_db(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        // private, но secret_hash = None
        let client = make_client_full(
            &pool,
            tenant,
            PermMask::all(),
            true,
            false,
            vec!["https://example.com/cb".into()],
            None,
            None,
        )
        .await;

        let svc = make_client_service(pool);
        let err = svc
            .validate_for_token(client, tenant, Some(b"some-secret-1234567890"))
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(TokenError::ClientSecretNotSet))
        ));
    }

    #[sqlx::test]
    async fn validate_for_token_private_correct_secret(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let secret = b"this-is-a-strong-secret-of-20+";
        let (hash, salt) = hash_client_secret(secret).await;
        let client = make_private_client(&pool, tenant, hash, salt).await;

        let svc = make_client_service(pool);
        let found = svc
            .validate_for_token(client, tenant, Some(secret))
            .await
            .unwrap();

        assert_eq!(found.id, client.as_uuid());
    }

    #[sqlx::test]
    async fn validate_for_token_private_wrong_secret(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let (hash, salt) = hash_client_secret(b"correct-secret-1234567").await;
        let client = make_private_client(&pool, tenant, hash, salt).await;

        let svc = make_client_service(pool);
        let err = svc
            .validate_for_token(client, tenant, Some(b"wrong-secret-123456789"))
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(TokenError::ClientSecretNotSet))
        ));
    }

    // =============================================================
    // hash_new_secret
    // =============================================================

    #[sqlx::test]
    async fn hash_new_secret_produces_hash_and_salt(pool: sqlx::PgPool) {
        let _ = make_tenant(&pool, "t1").await;
        let svc = make_client_service(pool);

        let (hash, salt) = svc
            .hash_new_secret(b"some-secret-1234567890")
            .await
            .unwrap();
        assert!(!hash.is_empty());
        assert!(salt.is_some());
    }
}
