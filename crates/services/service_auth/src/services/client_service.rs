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

        let requires_salt = self.hasher.requires_salt().unwrap_or(false);
        let salt = if requires_salt { salt } else { None };

        Ok((hashed, salt))
    }
}
