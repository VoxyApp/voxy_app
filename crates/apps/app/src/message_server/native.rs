//! Fake L3: exclusive full-history repository, never exposed to the client.
use super::cache::Cache;
use super::{After, Before, MessageServer, Page, SendAck, SendMessage};
use crate::storage::MessageCache;

#[derive(Debug)]
pub struct FakeMessageServer {
    cache: Cache,
}

impl FakeMessageServer {
    pub async fn ready(cache: MessageCache) -> Result<Self, String> {
        Ok(Self {
            cache: Cache::ready(cache).await?,
        })
    }

    pub fn send(
        &mut self,
        request: SendMessage,
    ) -> impl std::future::Future<Output = Result<SendAck, String>> + Send {
        async move { super::storage::MessageStorage::accept(&mut self.cache, &request).await }
    }

    pub async fn shutdown(&mut self) -> Result<(), String> {
        self.cache.shutdown().await
    }
}

impl MessageServer for FakeMessageServer {
    async fn send(&mut self, request: SendMessage) -> Result<SendAck, String> {
        FakeMessageServer::send(self, request).await
    }
    async fn shutdown(&mut self) -> Result<(), String> {
        FakeMessageServer::shutdown(self).await
    }

    async fn before(&mut self, request: Before) -> Result<Page, String> {
        tokio::time::sleep(std::time::Duration::from_millis(
            super::storage::network_latency_ms(),
        ))
        .await;
        super::storage::history(&mut self.cache, request).await
    }

    async fn after(&mut self, request: After) -> Result<Page, String> {
        tokio::time::sleep(std::time::Duration::from_millis(
            super::storage::network_latency_ms(),
        ))
        .await;
        super::storage::history_after(&mut self.cache, request).await
    }
}
