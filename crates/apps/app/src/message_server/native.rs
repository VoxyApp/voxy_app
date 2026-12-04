//! Fake L3: exclusive full-history repository, never exposed to the client.
use super::cache::{Cache, decode, encode};
use super::generator::{SimpleRng, mock_message};
use super::{Before, LATEST_SEQUENCE, MessageDto, MessageServer, PAGE_SIZE, PAYLOAD_VERSION, Page};
use crate::storage::MessageCache;
use lib_protocol::identifiers::{IdUuid, MessageId};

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

    pub async fn shutdown(&mut self) -> Result<(), String> {
        self.cache.shutdown().await
    }
}

impl MessageServer for FakeMessageServer {
    async fn shutdown(&mut self) -> Result<(), String> {
        FakeMessageServer::shutdown(self).await
    }

    async fn before(&mut self, request: Before) -> Result<Page, String> {
        tokio::time::sleep(std::time::Duration::from_millis(75)).await;
        let end = request.cursor.map_or(LATEST_SEQUENCE + 1, |c| c.sequence);
        if !(1..=LATEST_SEQUENCE + 1).contains(&end) {
            return Err("cursor outside fake server history".into());
        }
        let start = (end - i64::from(PAGE_SIZE)).max(1);
        let existing = self
            .cache
            .before(request.conversation, request.cursor)
            .await?;
        let mut existing = existing
            .into_iter()
            .map(decode)
            .collect::<Result<Vec<_>, _>>()?;
        existing.retain(|m| (start..end).contains(&m.sequence));
        let mut generated = Vec::new();
        let mut rng = SimpleRng::new();
        for sequence in start..end {
            if existing.iter().any(|m| m.sequence == sequence) {
                continue;
            }
            // Random identity deliberately has no relationship to sequence order.
            let id = MessageId::new_v4();
            generated.push(MessageDto {
                version: PAYLOAD_VERSION,
                sequence,
                revision: 1,
                message: mock_message(
                    &mut rng,
                    id,
                    matches!(request.conversation, super::ConversationId::Channel { .. }),
                ),
            });
        }
        if !generated.is_empty() {
            let rows = generated
                .iter()
                .map(encode)
                .collect::<Result<Vec<_>, _>>()?;
            self.cache.write(request.conversation, rows).await?;
        }
        existing.extend(generated);
        existing.sort_unstable_by_key(|m| m.sequence);
        Ok(Page {
            messages: existing,
            has_older: start > 1,
        })
    }
}
