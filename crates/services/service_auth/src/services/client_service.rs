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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use lib_crypto::random::{Rng, TryRandom};
    use lib_protocol::{
        Flags, PermMask, Region, TrustLevel,
        identifiers::{ClientId, IdUuid, SessionId, TenantId, UserId},
    };
    use lib_token::{
        Attributes,
        keystore::{KeyFile, KeyStore, KeyStoreConfig},
    };
    use rand::RngExt;

    use crate::services::TokenService;

    fn attrs() -> Attributes {
        Attributes {
            tenant_id: TenantId::new(1),
            region: Region::Russia,
            trust_level: TrustLevel::User,
            flags: Flags::EMAIL_VERIFIED,
            _reserved: 0,
        }
    }

    async fn make_service() -> TokenService {
        use ed25519_dalek::SigningKey;

        let tmp = tempfile::tempdir().unwrap();

        let mut keys = Vec::new();
        for (id, name) in [
            (crate::consts::key_id::ACCESS, "access_token"),
            (crate::consts::key_id::REFRESH, "refresh_token"),
            (crate::consts::key_id::ID, "id_token"),
            (crate::consts::key_id::CSRF, "csrf_token"),
            (crate::consts::key_id::TMP, "tmp_token"),
        ] {
            let mut seed = [0u8; 32];
            lib_crypto::random::rng().fill(&mut seed);
            let signing_key = SigningKey::from_bytes(&seed);
            let pub_key = signing_key.verifying_key();

            let priv_path = tmp.path().join(format!("{name}.key"));
            let pub_path = tmp.path().join(format!("{name}.pub"));

            std::fs::write(&priv_path, signing_key.to_bytes()).unwrap();
            std::fs::write(&pub_path, pub_key.to_bytes()).unwrap();

            keys.push((
                id,
                KeyFile::new()
                    .with_private_raw(Box::leak(
                        priv_path.to_string_lossy().into_owned().into_boxed_str(),
                    ))
                    .with_public_raw(Box::leak(
                        pub_path.to_string_lossy().into_owned().into_boxed_str(),
                    )),
            ));
        }

        let ks = KeyStore::from_config(KeyStoreConfig { keys })
            .await
            .unwrap();
        TokenService::new(Arc::new(ks))
    }

    #[tokio::test]
    async fn access_roundtrip() {
        let svc = make_service().await;
        let user_id = UserId::now_v7();
        let client_id = ClientId::now_v7();
        let session_id = SessionId::now_v7();

        let token = svc
            .generate_access(
                Some(user_id),
                client_id,
                session_id,
                PermMask::from_bits(0b11),
                attrs(),
            )
            .unwrap();

        let payload = svc.verify_access(&token).unwrap();
        assert_eq!(payload.user_id, Some(user_id));
        assert_eq!(payload.client_id, client_id);
        assert_eq!(payload.session_id, session_id);
        assert_eq!(payload.perm_mask.to_bits(), 0b11);
        assert_eq!(payload.attributes.tenant_id, TenantId::new(1));
    }

    #[tokio::test]
    async fn access_wrong_type() {
        let svc = make_service().await;
        let token = svc
            .generate_refresh(
                Some(UserId::now_v7()),
                ClientId::now_v7(),
                SessionId::now_v7(),
                TenantId::new(1),
                [42u8; 32],
            )
            .unwrap();

        assert!(svc.verify_access(&token).is_err());
    }

    #[tokio::test]
    async fn refresh_roundtrip() {
        let svc = make_service().await;
        let user_id = UserId::now_v7();
        let client_id = ClientId::now_v7();
        let session_id = SessionId::now_v7();
        let secret = [42u8; 32];

        let token = svc
            .generate_refresh(
                Some(user_id),
                client_id,
                session_id,
                TenantId::new(1),
                secret,
            )
            .unwrap();

        let payload = svc.verify_refresh(&token).unwrap();
        assert_eq!(payload.user_id, Some(user_id));
        assert_eq!(payload.session_id, session_id);
        assert_eq!(payload.client_id, client_id);
        assert_eq!(payload.secret, secret);
        assert_eq!(payload.tenant_id, TenantId::new(1));
    }

    #[tokio::test]
    async fn id_roundtrip() {
        let svc = make_service().await;
        let user_id = UserId::now_v7();
        let client_id = ClientId::now_v7();
        let session_id = SessionId::now_v7();

        let token = svc
            .generate_id(user_id, client_id, session_id, attrs(), Some(12345))
            .unwrap();

        let payload = svc.verify_id(&token).unwrap();
        assert_eq!(payload.user_id, user_id);
        assert_eq!(payload.nonce, Some(12345));
    }

    #[tokio::test]
    async fn csrf_no_session() {
        let svc = make_service().await;
        let token = svc.generate_csrf(None).unwrap();

        let payload = svc.verify(&token).unwrap();
        assert!(matches!(payload, lib_token::payload::Payload::Csrf(_)));
    }

    #[tokio::test]
    async fn csrf_with_session() {
        let svc = make_service().await;
        let session_id = SessionId::now_v7();
        let token = svc.generate_csrf(Some(session_id)).unwrap();

        match svc.verify(&token).unwrap() {
            lib_token::payload::Payload::Csrf(p) => {
                assert_eq!(p.session_id, Some(session_id));
            }
            _ => panic!("expected csrf"),
        }
    }

    #[tokio::test]
    async fn tampered_token_rejected() {
        let svc = make_service().await;
        let token = svc
            .generate_access(
                Some(UserId::now_v7()),
                ClientId::now_v7(),
                SessionId::now_v7(),
                PermMask::none(),
                attrs(),
            )
            .unwrap();

        let mut chars: Vec<char> = token.chars().collect();
        let last = chars.len() - 1;
        chars[last] = if chars[last] == 'A' { 'B' } else { 'A' };
        let tampered: String = chars.into_iter().collect();

        assert!(svc.verify_access(&tampered).is_err());
    }

    #[test]
    fn key_ids_are_distinct() {
        let ids = vec![
            crate::consts::key_id::ACCESS.0,
            crate::consts::key_id::REFRESH.0,
            crate::consts::key_id::ID.0,
            crate::consts::key_id::CSRF.0,
            crate::consts::key_id::TMP.0,
        ];
        let ids_len = ids.len();

        let mut sorted = ids;
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), ids_len, "KeyIds must be unique");
    }
}
