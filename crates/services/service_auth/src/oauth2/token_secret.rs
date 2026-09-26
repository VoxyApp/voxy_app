//! `TokenSecret` — одноразовый секрет для `PackedTokenState` (code).
//!
//! Хранится в Redis по ключу `oauth2:code:<nonce>`, TTL `CODE_TTL_SEC`. На `/token`
//! извлекается через `GETDEL`, чтобы code был одноразовым. Если Redis
//! недоступен — code невалиден (fail-closed).

use grapple_db::redis::{AsyncCommands, Client as RedisClient};
use lib_auth::Nonce;
use lib_crypto::{hash::Sha256Hash, random::TryRandom, secret::Secret32};

use crate::consts::oauth2;
use crate::error::{Error, Result};

const KEY_PREFIX: &[u8] = b"oauth2:code:";
const KEY_PREFIX_LEN: usize = KEY_PREFIX.len();
const NONCE_LEN: usize = 16;
const KEY_LEN: usize = KEY_PREFIX_LEN + NONCE_LEN;

#[repr(transparent)]
#[derive(Clone, PartialEq, Eq)]
pub struct TokenSecret(pub Secret32);

impl TokenSecret {
    pub fn try_rand() -> lib_crypto::Result<Self> {
        Ok(Self(Secret32::try_rand()?))
    }

    pub fn as_secret(&self) -> Secret32 {
        self.0.clone()
    }

    pub const fn as_bytes(&self) -> [u8; 32] {
        self.0.as_bytes()
    }

    pub const fn as_ref(&self) -> &[u8; 32] {
        self.0.as_ref()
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

/// Бинарный ключ Redis: `[b"oauth2:code:"][nonce; 16]`.
/// Стек, без аллокаций.
#[inline(always)]
fn redis_key(nonce: &Nonce) -> [u8; KEY_LEN] {
    let mut key = [0u8; KEY_LEN];
    key[..KEY_PREFIX_LEN].copy_from_slice(KEY_PREFIX);
    key[KEY_PREFIX_LEN..].copy_from_slice(nonce.as_ref());
    key
}

pub async fn store_token_secret(
    redis: &RedisClient,
    nonce: &Nonce,
    secret: &TokenSecret,
) -> Result<()> {
    let key = redis_key(nonce);

    redis
        .set_ex(&(&key, secret.as_ref()), oauth2::CODE_TTL_SEC)
        .await?;

    Ok(())
}

pub async fn take_token_secret(redis: &RedisClient, nonce: &Nonce) -> Result<Option<TokenSecret>> {
    let key = redis_key(nonce);

    match redis.get_del::<[u8; 32], _>(&key).await? {
        Some(b) => {
            let secret = TokenSecret(Secret32::from_bytes(b));
            Ok(Some(secret))
        }
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn redis() -> grapple_db::redis::Client {
        grapple_db::redis::Client::default().await.expect("redis")
    }

    #[tokio::test]
    async fn store_and_take_roundtrip() {
        let redis = redis().await;
        let nonce = Nonce::try_rand().unwrap();
        let secret = TokenSecret::try_rand().unwrap();

        store_token_secret(&redis, &nonce, &secret).await.unwrap();

        let taken = take_token_secret(&redis, &nonce).await.unwrap();
        assert!(taken.is_some());
        assert_eq!(taken.unwrap().as_bytes(), secret.as_bytes());
    }

    #[tokio::test]
    async fn take_is_one_shot() {
        let redis = redis().await;
        let nonce = Nonce::try_rand().unwrap();
        let secret = TokenSecret::try_rand().unwrap();

        store_token_secret(&redis, &nonce, &secret).await.unwrap();

        assert!(take_token_secret(&redis, &nonce).await.unwrap().is_some());
        assert!(take_token_secret(&redis, &nonce).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn take_unknown_nonce_returns_none() {
        let redis = redis().await;
        let nonce = Nonce::try_rand().unwrap();
        assert!(take_token_secret(&redis, &nonce).await.unwrap().is_none());
    }
}
