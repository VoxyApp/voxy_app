use super::ModelManager;
use crate::core::db::RedisClient;
use std::sync::Arc;

impl ModelManager {
    pub fn with_redis(mut self, redis: Arc<RedisClient>) -> Self {
        self.redis = Some(redis);
        self
    }

    pub fn redis(&self) -> Option<Arc<RedisClient>> {
        self.redis.clone()
    }

    pub fn redis_unwrap(&self) -> Arc<RedisClient> {
        self.redis
            .as_ref()
            .expect("Redis client not initialized")
            .clone()
    }
}
