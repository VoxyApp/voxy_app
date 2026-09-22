use std::sync::Arc;

use super::Result;
use crate::core::caching::Caching;
use async_trait::async_trait;
use grapple_db::redis::{AsyncCommands, Client as RedisClient};

#[derive(Clone, Debug)]
pub struct RedisCache {
    inner: Arc<RedisClient>,
}

impl RedisCache {
    pub fn new(redis: Arc<RedisClient>) -> Self {
        Self { inner: redis }
    }

    pub async fn from_url(url: &str) -> Result<Self> {
        let redis = RedisClient::from_url(url).await?;

        Ok(Self {
            inner: Arc::new(redis),
        })
    }

    pub async fn default() -> Result<Self> {
        let redis = RedisClient::default().await?;

        Ok(Self {
            inner: Arc::new(redis),
        })
    }

    pub fn client(&self) -> &RedisClient {
        &self.inner
    }

    // region:    --- Common Implementation Methods

    #[inline]
    async fn get_impl(&self, key: &str) -> Result<Option<Vec<u8>>> {
        let mut connection = self.inner.connection().await?;
        let result: Option<Vec<u8>> = connection.get(key).await?;
        Ok(result)
    }

    #[inline]
    async fn set_impl(&self, key: &str, value: &[u8], ttl: Option<u64>) -> Result<()> {
        let mut connection = self.inner.connection().await?;
        let value = value.to_vec();

        if let Some(ttl_secs) = ttl {
            connection.set_ex::<_, _, ()>(key, value, ttl_secs).await?;
        } else {
            connection.set::<_, _, ()>(key, value).await?;
        }

        Ok(())
    }

    #[inline]
    async fn delete_impl(&self, key: &str) -> Result<()> {
        self.inner.del(key).await?;
        Ok(())
    }

    #[inline]
    async fn exists_impl(&self, key: &str) -> Result<bool> {
        let value = self.inner.exists(key).await?;
        Ok(value)
    }

    // endregion: --- Common Implementation Methods
}

#[async_trait]
impl Caching for Arc<RedisCache> {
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
impl Caching for RedisCache {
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

// region:    --- Froms

impl From<RedisCache> for super::Cache {
    fn from(cache: RedisCache) -> Self {
        super::Cache::Redis(Arc::new(cache))
    }
}

// endregion: --- Froms

// region:    --- Tests

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use bincode::{Decode, Encode};

    #[derive(Debug, Encode, Decode, PartialEq)]
    struct TestData {
        id: u32,
        name: String,
    }

    #[tokio::test]
    async fn test_redis_basic_operations() -> Result<()> {
        let cache = RedisCache::default().await?;

        // Test set and get
        let data = TestData {
            id: 1,
            name: "test".to_string(),
        };
        let encoded = crate::core::caching::codec::encode(&data)?;

        cache.set("key1", &encoded, Some(60)).await?;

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
    async fn test_redis_parse_operations() -> Result<()> {
        let cache = RedisCache::default().await?;

        let data = TestData {
            id: 42,
            name: "parsed".to_string(),
        };

        // Test set_serialize and get_parse
        cache.set_serialize("key2", &data, Some(30)).await?;

        let retrieved: Option<TestData> = cache.get_parse("key2").await?;
        assert_eq!(Some(data), retrieved);

        // Cleanup
        cache.delete("key2").await?;

        Ok(())
    }

    #[tokio::test]
    async fn test_redis_ttl_operations() -> Result<()> {
        let cache = RedisCache::default().await?;

        let data = TestData {
            id: 123,
            name: "ttl_test".to_string(),
        };

        // Test with TTL
        cache.set_serialize("ttl_key", &data, Some(1)).await?; // 1 second TTL

        // Should exist immediately
        assert!(cache.exists("ttl_key").await?);

        let retrieved: Option<TestData> = cache.get_parse("ttl_key").await?;
        assert_eq!(Some(data), retrieved);

        // Wait for TTL to expire
        tokio::time::sleep(Duration::from_secs(2)).await;

        // Should not exist after TTL
        assert!(!cache.exists("ttl_key").await?);
        let retrieved: Option<TestData> = cache.get_parse("ttl_key").await?;
        assert_eq!(None, retrieved);

        Ok(())
    }
}

// endregion: --- Tests
