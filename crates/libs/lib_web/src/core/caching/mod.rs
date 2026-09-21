use async_trait::async_trait;
use codec::{decode, encode, Decode, Encode};
use std::sync::Arc;

pub mod moka;
pub mod redis;

pub mod codec;

mod error;

use enum_dispatch::enum_dispatch;
pub use error::{Error, Result};

#[enum_dispatch]
#[derive(Debug, Clone)]
pub enum Cache {
    Moka(Arc<moka::MokaCache>),
    Redis(Arc<redis::RedisCache>),
}

#[async_trait]
#[enum_dispatch(Cache)]
pub trait Caching: Send + Sync {
    async fn get(&self, key: &str) -> Result<Option<Vec<u8>>>;
    async fn get_parse<T>(&self, key: &str) -> Result<Option<T>>
    where
        T: Decode<()>,
    {
        match self.get(key).await? {
            Some(data) => {
                let value = decode(&data)?;
                Ok(Some(value))
            }
            None => Ok(None),
        }
    }
    async fn set(&self, key: &str, value: &[u8], ttl: Option<u64>) -> Result<()>;
    async fn set_serialize<T>(&self, key: &str, value: &T, ttl: Option<u64>) -> Result<()>
    where
        T: Encode + Send + Sync,
    {
        let data = encode(value)?;
        self.set(key, &data, ttl).await
    }
    async fn delete(&self, key: &str) -> Result<()>;
    async fn exists(&self, key: &str) -> Result<bool>;
}
