// Re-export для удобства
#[allow(unused)]
use std::sync::Arc;

mod cache;
mod redis;
mod scylla;

#[derive(Debug, Clone)]
pub struct ModelManager {
    redis: Option<Arc<crate::core::db::RedisClient>>,
    scylla: Option<Arc<crate::core::db::ScyllaClient>>,
    cache: Option<crate::core::caching::Cache>,
}

impl ModelManager {
    pub fn new() -> Self {
        Self {
            redis: None,
            scylla: None,
            cache: None,
        }
    }

    pub fn is_initialized(&self) -> bool {
        let mut initialized = true;

        {
            initialized &= self.scylla.is_some();
        }

        {
            initialized &= self.redis.is_some();
        }

        {
            initialized &= self.cache.is_some();
        }

        initialized
    }
}

// Реализация Default
impl Default for ModelManager {
    fn default() -> Self {
        Self::new()
    }
}
