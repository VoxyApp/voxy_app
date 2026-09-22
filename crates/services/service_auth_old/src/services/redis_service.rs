use lib_web::core::db::RedisClient;
use lib_web::Result;
use std::sync::Arc;

#[derive(Clone)]
pub struct RedisService {
    redis: Arc<RedisClient>,
}

impl RedisService {
    pub fn new(redis: Arc<RedisClient>) -> Self {
        Self { redis }
    }

    /// Store token secret with expiration
    pub async fn store_token_secret(
        &self,
        key: &[u8],
        secret: &[u8; 32],
        ttl_seconds: u64,
    ) -> Result<()> {
        self.redis.set_ex(&(key, secret), ttl_seconds).await?;
        Ok(())
    }

    /// Get and delete token secret
    pub async fn get_del_token_secret(&self, key: &[u8]) -> Result<Option<[u8; 32]>> {
        let secret = self.redis.get_del::<[u8; 32], _>(key).await?;
        Ok(secret)
    }
}
