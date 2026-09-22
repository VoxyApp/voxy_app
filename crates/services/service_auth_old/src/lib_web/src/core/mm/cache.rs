use crate::core::caching::Cache;

use super::ModelManager;

impl ModelManager {
    pub fn with_cache(mut self, cache: impl Into<Cache>) -> Self {
        self.cache = Some(cache.into());
        self
    }

    pub fn cache(&self) -> Option<&Cache> {
        self.cache.as_ref()
    }

    pub fn cache_owned(&self) -> Option<Cache> {
        self.cache.clone()
    }

    pub fn cache_unwrap(&self) -> &Cache {
        self.cache.as_ref().expect("Cache is not initialized")
    }
}
