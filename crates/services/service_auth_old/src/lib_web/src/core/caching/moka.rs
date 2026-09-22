// lib_core/src/caching/moka_cache.rs
use std::{sync::Arc, time::Duration};

use super::Result;
use crate::core::caching::Caching;
use async_trait::async_trait;
use moka::future::Cache;

#[derive(Clone, Debug)]
pub struct MokaCache {
    inner: Cache<String, Vec<u8>>,
}

impl MokaCache {
    pub fn new(max_capacity: u64) -> Self {
        let inner = Cache::builder()
            .max_capacity(max_capacity)
            .time_to_live(Duration::from_secs(300))
            .build();

        Self { inner }
    }

    pub fn builder() -> MokaCacheBuilder {
        MokaCacheBuilder::new()
    }

    #[inline]
    async fn get_impl(&self, key: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.inner.get(key).await)
    }

    #[inline]
    async fn set_impl(&self, key: &str, value: &[u8], _ttl: Option<u64>) -> Result<()> {
        self.inner.insert(key.to_string(), value.to_vec()).await;
        Ok(())
    }

    #[inline]
    async fn delete_impl(&self, key: &str) -> Result<()> {
        self.inner.invalidate(key).await;
        Ok(())
    }

    #[inline]
    async fn exists_impl(&self, key: &str) -> Result<bool> {
        Ok(self.inner.contains_key(key))
    }
}

#[async_trait]
impl Caching for Arc<MokaCache> {
    async fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        self.get_impl(key).await
    }

    async fn set(&self, key: &str, value: &[u8], ttl: Option<u64>) -> Result<()> {
        self.set_impl(key, value, ttl).await
    }

    async fn delete(&self, key: &str) -> Result<()> {
        self.delete_impl(key).await
    }

    async fn exists(&self, key: &str) -> Result<bool> {
        self.exists_impl(key).await
    }
}

#[async_trait]
impl Caching for MokaCache {
    async fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        self.get_impl(key).await
    }

    async fn set(&self, key: &str, value: &[u8], ttl: Option<u64>) -> Result<()> {
        self.set_impl(key, value, ttl).await
    }

    async fn delete(&self, key: &str) -> Result<()> {
        self.delete_impl(key).await
    }

    async fn exists(&self, key: &str) -> Result<bool> {
        self.exists_impl(key).await
    }
}

// region:    --- Builder

pub struct MokaCacheBuilder {
    max_capacity: Option<u64>,
    time_to_live: Option<Duration>,
    time_to_idle: Option<Duration>,
}

impl MokaCacheBuilder {
    pub fn new() -> Self {
        Self {
            max_capacity: None,
            time_to_live: None,
            time_to_idle: None,
        }
    }

    pub fn max_capacity(mut self, capacity: u64) -> Self {
        self.max_capacity = Some(capacity);
        self
    }

    pub fn time_to_live(mut self, duration: Duration) -> Self {
        self.time_to_live = Some(duration);
        self
    }

    pub fn time_to_idle(mut self, duration: Duration) -> Self {
        self.time_to_idle = Some(duration);
        self
    }

    pub fn build(self) -> MokaCache {
        let mut builder = Cache::builder();

        if let Some(capacity) = self.max_capacity {
            builder = builder.max_capacity(capacity);
        }

        if let Some(ttl) = self.time_to_live {
            builder = builder.time_to_live(ttl);
        }

        if let Some(tti) = self.time_to_idle {
            builder = builder.time_to_idle(tti);
        }

        let inner = builder.build();

        MokaCache { inner }
    }
}

impl Default for MokaCacheBuilder {
    fn default() -> Self {
        Self::new()
    }
}

// endregion: --- Builder

// region:    --- Froms

impl From<MokaCache> for super::Cache {
    fn from(cache: MokaCache) -> Self {
        super::Cache::Moka(Arc::new(cache))
    }
}

// endregion: --- Froms

// region:    --- Tests

#[cfg(test)]
mod tests {
    use super::*;
    use bincode::{Decode, Encode};

    #[derive(Debug, Encode, Decode, PartialEq)]
    struct TestData {
        id: u32,
        name: String,
    }

    #[tokio::test]
    async fn test_moka_basic_operations() -> Result<()> {
        let cache = MokaCache::new(100);

        // Test set and get
        let data = TestData {
            id: 1,
            name: "test".to_string(),
        };
        let encoded = crate::core::caching::codec::encode(&data)?;

        cache.set("key1", &encoded, None).await?;

        let retrieved = cache.get("key1").await?.unwrap();
        let decoded: TestData = crate::core::caching::codec::decode(&retrieved)?;

        assert_eq!(data, decoded);

        // Test exists
        assert!(cache.exists("key1").await?);

        // Test delete
        cache.delete("key1").await?;
        assert!(!cache.exists("key1").await?);

        Ok(())
    }

    #[tokio::test]
    async fn test_moka_parse_operations() -> Result<()> {
        let cache = MokaCache::new(100);

        let data = TestData {
            id: 42,
            name: "parsed".to_string(),
        };

        // Test set_serialize and get_parse
        cache.set_serialize("key2", &data, None).await?;

        let retrieved: Option<TestData> = cache.get_parse("key2").await?;
        assert_eq!(Some(data), retrieved);

        Ok(())
    }
}
// endregion: --- Tests
