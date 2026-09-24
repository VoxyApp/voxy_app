//! `TokenSecret` — одноразовый секрет для `PackedTokenState` (code).
//!
//! Хранится в Redis по ключу `nonce`, TTL `CODE_TTL_SEC`. На `/token`
//! извлекается через `GETDEL`, чтобы code был одноразовым. Если Redis
//! недоступен — code невалиден (fail-closed).

use grapple_db::redis::{AsyncCommands, Client as RedisClient};
use lib_auth::Nonce;
use lib_crypto::{hash::Sha256Hash, random::TryRandom, secret::Secret32};

use crate::consts::oauth2;
use crate::error::{Error, Result};

#[repr(transparent)]
#[derive(Clone, PartialEq, Eq)]
pub struct TokenSecret(pub Secret32);

impl TokenSecret {
    pub fn try_rand() -> lib_crypto::Result<Self> {
        Ok(Self(Secret32::try_rand()?))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        self.0.as_bytes()
    }

    pub fn hash(&self) -> Sha256Hash {
        Sha256Hash::from_secret(&self.0)
    }
}

impl std::fmt::Debug for TokenSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TokenSecret(<redacted>)")
    }
}

// =============================================================
// Redis helpers
// =============================================================

fn key(nonce: &Nonce) -> Vec<u8> {
    nonce.as_bytes().to_vec()
}

pub async fn store_token_secret(
    redis: &RedisClient,
    nonce: &Nonce,
    secret: &TokenSecret,
) -> Result<()> {
    let mut conn = redis.connection().await?;
    let _: () = conn
        .set_ex(key(nonce), secret.as_bytes().to_vec(), oauth2::CODE_TTL_SEC)
        .await
        .map_err(|e| Error::Redis(e.into()))?;
    Ok(())
}

pub async fn take_token_secret(redis: &RedisClient, nonce: &Nonce) -> Result<Option<TokenSecret>> {
    let mut conn = redis.connection().await?;
    let bytes: Option<Vec<u8>> = conn
        .get_del(key(nonce))
        .await
        .map_err(|e| Error::Redis(e.into()))?;

    match bytes {
        Some(b) => {
            let secret = TokenSecret(Secret32::from_slice(&b)?);
            Ok(Some(secret))
        }
        None => Ok(None),
    }
}
