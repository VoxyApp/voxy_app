//! Native background coordinator. UI submits/polls bounded queues; no DB work in draw.
use crate::message_server::cache::{Cache, decode, encode};
use crate::message_server::{Before, ConversationId, MessageServer, PAGE_SIZE, Page};
use crate::storage::MessageCache;
use crossfire::{AsyncRx, AsyncTx, TryRecvError, TrySendError, spsc};
use std::collections::HashSet;
use std::sync::Arc;

const QUEUE_CAPACITY: usize = 32;

/// Rejected work stays with the caller and is not entered into deduplication.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmitError {
    Full(Before),
    Closed(Before),
}

impl std::fmt::Display for SubmitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Full(_) => f.write_str("message runtime request queue full"),
            Self::Closed(_) => f.write_str("message runtime request queue closed"),
        }
    }
}

impl std::error::Error for SubmitError {}

#[derive(Debug)]
pub struct RuntimeEvent {
    pub request: Before,
    pub result: Result<Page, String>,
}

#[derive(Debug)]
pub struct MessageRuntime {
    requests: Option<AsyncTx<spsc::Array<Before>>>,
    events: AsyncRx<spsc::Array<RuntimeEvent>>,
    pending: HashSet<Before>,
    worker: tokio::task::JoinHandle<Result<(), String>>,
    wake: Wake,
}

#[derive(Clone)]
struct Wake(Arc<dyn Fn() + Send + Sync>);

impl std::fmt::Debug for Wake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Wake(..)")
    }
}

impl MessageRuntime {
    pub fn request_repaint(&self) {
        (self.wake.0)();
    }
}

impl MessageRuntime {
    /// Call inside the application's Tokio runtime. Both caches must be exclusive
    /// handles on DIFFERENT database files; the server handle stays inside `server`.
    pub fn start<S: MessageServer>(
        client: MessageCache,
        server: S,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let handle = tokio::runtime::Handle::try_current().map_err(|e| e.to_string())?;
        let (requests, receiver) = spsc::bounded_async(QUEUE_CAPACITY);
        let (sender, events) = spsc::bounded_async(QUEUE_CAPACITY);
        let wake = Wake(Arc::new(wake));
        let worker = handle.spawn(run(client, server, receiver, sender, Arc::clone(&wake.0)));
        Ok(Self {
            requests: Some(requests),
            events,
            pending: HashSet::new(),
            worker,
            wake,
        })
    }

    /// Compatibility facade for the current L1 error presentation.
    pub fn request(&mut self, request: Before) -> Result<(), String> {
        self.try_request(request).map_err(|error| error.to_string())
    }

    /// Full/closed retains the request; only accepted work is deduplicated.
    pub fn try_request(&mut self, request: Before) -> Result<(), SubmitError> {
        if self.pending.contains(&request) {
            return Ok(());
        }
        let sender = self.requests.as_mut().ok_or(SubmitError::Closed(request))?;
        match sender.try_send(request) {
            Ok(()) => {
                self.pending.insert(request);
                Ok(())
            }
            Err(TrySendError::Full(request)) => Err(SubmitError::Full(request)),
            Err(TrySendError::Disconnected(request)) => Err(SubmitError::Closed(request)),
        }
    }

    pub fn try_recv(&mut self) -> Result<Option<RuntimeEvent>, String> {
        match self.events.try_recv() {
            Ok(event) => {
                self.pending.remove(&event.request);
                Ok(Some(event))
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err("message runtime closed".into()),
        }
    }

    pub fn is_pending(&self, conversation: ConversationId) -> bool {
        self.pending.iter().any(|r| r.conversation == conversation)
    }

    /// Drain completions while joining so result backpressure cannot deadlock close.
    pub async fn shutdown(mut self) -> Result<(), String> {
        drop(self.requests.take());
        while self.events.recv().await.is_ok() {}
        self.worker.await.map_err(|e| e.to_string())?
    }
}

async fn run<S: MessageServer>(
    client: MessageCache,
    mut server: S,
    requests: AsyncRx<spsc::Array<Before>>,
    events: AsyncTx<spsc::Array<RuntimeEvent>>,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> Result<(), String> {
    // Startup failure is delivered for every accepted request, not hidden in a task.
    let mut client = Cache::ready(client).await;
    while let Ok(request) = requests.recv().await {
        let result = match &mut client {
            Ok(cache) => load(cache, &mut server, request).await,
            Err(error) => Err(error.to_owned()),
        };
        if events.send(RuntimeEvent { request, result }).await.is_err() {
            break;
        }
        wake();
    }
    let client_close = match &mut client {
        Ok(cache) => cache.shutdown().await,
        Err(error) => Err(error.to_owned()),
    };
    let server_close = server.shutdown().await;
    client_close.and(server_close)
}

async fn load<S: MessageServer>(
    client: &mut Cache,
    server: &mut S,
    request: Before,
) -> Result<Page, String> {
    // Validate before subtraction or the cache fast path, including hostile cursors.
    if request.cursor.is_some_and(|cursor| {
        !(1..=crate::message_server::LATEST_SEQUENCE + 1).contains(&cursor.sequence)
    }) {
        return Err("cursor outside fake server history".into());
    }
    let rows = client.before(request.conversation, request.cursor).await?;
    let cached = rows
        .into_iter()
        .map(decode)
        .collect::<Result<Vec<_>, _>>()?;
    // Count alone is insufficient: a cache can contain holes or stale latest data.
    let end = request
        .cursor
        .map_or(crate::message_server::LATEST_SEQUENCE + 1, |c| c.sequence);
    let start = (end - i64::from(PAGE_SIZE)).max(1);
    let complete = cached.len() == (end - start) as usize
        && cached
            .iter()
            .enumerate()
            .all(|(i, m)| m.sequence == start + i as i64);
    if complete {
        return Ok(Page {
            messages: cached,
            has_older: start > 1,
        });
    }
    let page = server.before(request).await?;
    validate_page(request, &page)?;
    if !page.messages.is_empty() {
        client
            .write(
                request.conversation,
                page.messages
                    .iter()
                    .map(encode)
                    .collect::<Result<Vec<_>, _>>()?,
            )
            .await?;
    }
    Ok(page)
}

fn validate_page(request: Before, page: &Page) -> Result<(), String> {
    let end = request
        .cursor
        .map_or(crate::message_server::LATEST_SEQUENCE + 1, |c| c.sequence);
    if page.messages.len() > PAGE_SIZE as usize
        || page.messages.iter().any(|m| {
            m.sequence <= 0
                || m.sequence >= end
                || m.version != crate::message_server::PAYLOAD_VERSION
        })
        || page
            .messages
            .windows(2)
            .any(|w| w[0].sequence >= w[1].sequence)
    {
        return Err("invalid server history page".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
