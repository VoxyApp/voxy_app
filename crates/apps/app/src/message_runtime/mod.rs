//! Native background coordinator. UI submits/polls bounded queues; no DB work in draw.
use crate::message_server::cache::Cache;
#[cfg(test)]
use crate::message_server::cache::{decode, encode};
use crate::message_server::storage::MessageStorage;
use crate::message_server::{
    After, Before, ConversationId, HistoryRequest, MessageServer, PAGE_SIZE, Page, PendingMessage,
    SendAck, SendMessage,
};
use crate::storage::MessageCache;
use crossfire::{AsyncRx, AsyncTx, TryRecvError, TrySendError, spsc};
use lib_bus::{BusReceiverAsync, LocalBus};
use lib_protocol::Identity;
use lib_protocol::identifiers::IdUuid;
use rustc_hash::FxHashSet;
use std::sync::Arc;

mod events;
pub use events::{
    DeliveryEvent, HistoryWindow, MessageReference, Notification, RuntimeEvent, RuntimeNotification,
};

const QUEUE_CAPACITY: usize = 32;
const SERVER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Rejected work stays with the caller and is not entered into deduplication.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmitError {
    Full(HistoryRequest),
    Closed(HistoryRequest),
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
pub struct MessageRuntime {
    observers: LocalBus<RuntimeNotification>,
    sends: Option<AsyncTx<spsc::Array<SendMessage>>>,
    delivery: AsyncRx<spsc::Array<DeliveryEvent>>,
    requests: Option<AsyncTx<spsc::Array<HistoryRequest>>>,
    events: AsyncRx<spsc::Array<RuntimeEvent>>,
    pending: FxHashSet<HistoryRequest>,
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
    /// Register one independent consumer, not one subscription per pane.
    /// A disconnected receiver MUST discard its stale view, reload authoritative
    /// history/pending state, and resubscribe. Queued events may precede the gap.
    /// Reusing an identity replaces its subscription; no events are replayed.
    pub fn subscribe(&mut self, identity: Identity) -> BusReceiverAsync<RuntimeNotification> {
        self.observers.subscribe(identity)
    }

    pub fn unsubscribe(&mut self, identity: Identity) -> bool {
        self.observers.unsubscribe(identity)
    }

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
        let (sends, send_receiver) = spsc::bounded_async(QUEUE_CAPACITY);
        let (delivery_sender, delivery) = spsc::bounded_async(QUEUE_CAPACITY);
        let wake = Wake(Arc::new(wake));
        let worker = handle.spawn(run(
            client,
            server,
            receiver,
            sender,
            send_receiver,
            delivery_sender,
            Arc::clone(&wake.0),
        ));
        Ok(Self {
            observers: LocalBus::new().map_err(|error| error.to_string())?,
            sends: Some(sends),
            delivery,
            requests: Some(requests),
            events,
            pending: FxHashSet::default(),
            worker,
            wake,
        })
    }

    pub fn send_message(&mut self, request: SendMessage) -> Result<(), String> {
        self.sends
            .as_mut()
            .ok_or("message runtime closed")?
            .try_send(request)
            .map_err(|error| error.to_string())
    }

    pub fn retry_message(&mut self, request: SendMessage) -> Result<(), String> {
        self.send_message(request)
    }

    pub fn try_recv_delivery(&mut self) -> Result<Option<DeliveryEvent>, String> {
        match self.delivery.try_recv() {
            Ok(event) => {
                self.observers.publish(RuntimeNotification::from(&event));
                Ok(Some(event))
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err("message delivery runtime closed".into()),
        }
    }

    /// Compatibility facade for the current L1 error presentation.
    pub fn request(&mut self, request: impl Into<HistoryRequest>) -> Result<(), String> {
        self.try_request(request).map_err(|error| error.to_string())
    }

    /// Full/closed retains the request; only accepted work is deduplicated.
    pub fn try_request(&mut self, request: impl Into<HistoryRequest>) -> Result<(), SubmitError> {
        let request = request.into();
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
                self.observers.publish(RuntimeNotification::from(&event));
                Ok(Some(event))
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err("message runtime closed".into()),
        }
    }

    pub fn is_pending(&self, conversation: ConversationId) -> bool {
        self.pending
            .iter()
            .any(|r| r.conversation() == conversation)
    }

    /// Drain completions while joining so result backpressure cannot deadlock close.
    pub async fn shutdown(mut self) -> Result<(), String> {
        drop(self.requests.take());
        drop(self.sends.take());
        let mut history_open = true;
        let mut delivery_open = true;
        while history_open || delivery_open {
            tokio::select! {
                result = self.events.recv(), if history_open => history_open = result.is_ok(),
                result = self.delivery.recv(), if delivery_open => delivery_open = result.is_ok(),
            }
        }
        self.worker.await.map_err(|e| e.to_string())?
    }
}

async fn run<S: MessageServer>(
    client: MessageCache,
    server: S,
    requests: AsyncRx<spsc::Array<HistoryRequest>>,
    events: AsyncTx<spsc::Array<RuntimeEvent>>,
    sends: AsyncRx<spsc::Array<SendMessage>>,
    mut delivery: AsyncTx<spsc::Array<DeliveryEvent>>,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> Result<(), String> {
    let mut server = TimedServer(server);
    // Startup failure is delivered for every accepted request, not hidden in a task.
    let mut client = Cache::ready(client).await;
    let mut after = 0;
    // Recovery must not scan intents created by newly accepted send commands.
    loop {
        let page = match &mut client {
            Ok(cache) => MessageStorage::pending(cache, &after).await?,
            Err(_) => break,
        };
        let (pending, cursor) = page;
        after = cursor;
        let count = pending.len();
        if count == 0 {
            break;
        }

        // Restored owns the records; the send contract consumes each retry request.
        let requests: Vec<_> = pending.iter().map(|p| p.request.clone()).collect();
        if delivery
            .send(DeliveryEvent::Restored(pending))
            .await
            .is_err()
        {
            break;
        }
        wake();
        for request in requests {
            deliver(&mut client, &mut server, request, &mut delivery, &wake).await;
        }
        if count < 16 {
            break;
        }
    }
    let mut history_open = true;
    let mut sends_open = true;
    while history_open || sends_open {
        tokio::select! {
            request = requests.recv(), if history_open => match request {
                Ok(request) => {
                    let result = match &mut client { Ok(cache) => load(cache, &mut server, request).await, Err(error) => Err(error.to_owned()) };
                    if events.send(RuntimeEvent { request, result }).await.is_err() { break; }
                    wake();
                }
                Err(_) => history_open = false,
            },
            request = sends.recv(), if sends_open => match request {
                Ok(request) => deliver(&mut client, &mut server, request, &mut delivery, &wake).await,
                Err(_) => sends_open = false,
            },
        }
    }
    let client_close = match &mut client {
        Ok(cache) => cache.shutdown().await,
        Err(error) => Err(error.to_owned()),
    };
    let server_close = server.shutdown().await;
    client_close.and(server_close)
}

async fn deliver<S: MessageServer>(
    client: &mut Result<Cache, String>,
    server: &mut S,
    request: SendMessage,
    delivery: &mut AsyncTx<spsc::Array<DeliveryEvent>>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) {
    let conversation = request.conversation;
    let nonce = request.nonce;
    let delivery_work = &mut *delivery;
    let result = async move {
        let cache = client.as_mut().map_err(|e| e.to_owned())?;
        let pending = PendingMessage {
            request,
            error: None,
        };
        cache.put_pending(&pending).await?;
        delivery_work
            .send(DeliveryEvent::Persisted {
                conversation,
                nonce,
            })
            .await
            .map_err(|e| e.to_string())?;
        wake();
        // The transport consumes a copy; shared policy retains the durable body.
        let remote = async {
            tokio::time::timeout(SERVER_TIMEOUT, server.send(pending.request.clone()))
                .await
                .map_err(|_| "server send timed out".to_owned())?
        };
        let request = pending.request.clone();
        crate::message_server::storage::send(cache, request, remote).await
    }
    .await;
    let event = match result {
        Ok(ack) => DeliveryEvent::Accepted(ack),
        Err(error) => DeliveryEvent::Failed {
            conversation,
            nonce,
            error,
        },
    };
    let _ = delivery.send(event).await;
    wake();
}

async fn load<S: MessageServer>(
    client: &mut Cache,
    server: &mut S,
    request: HistoryRequest,
) -> Result<Page, String> {
    match request {
        HistoryRequest::Before(request) => {
            crate::message_server::storage::load(client, server, request).await
        }
        HistoryRequest::After(request) => {
            crate::message_server::storage::load_after(client, server, request).await
        }
    }
}

#[cfg(test)]
mod tests;

struct TimedServer<S>(S);
impl<S: MessageServer> MessageServer for TimedServer<S> {
    async fn send(&mut self, request: SendMessage) -> Result<SendAck, String> {
        self.0.send(request).await
    }
    async fn before(&mut self, request: Before) -> Result<Page, String> {
        tokio::time::timeout(SERVER_TIMEOUT, self.0.before(request))
            .await
            .map_err(|_| "server history timed out".to_owned())?
    }
    async fn after(&mut self, request: After) -> Result<Page, String> {
        tokio::time::timeout(SERVER_TIMEOUT, self.0.after(request))
            .await
            .map_err(|_| "server history timed out".to_owned())?
    }
    async fn shutdown(&mut self) -> Result<(), String> {
        self.0.shutdown().await
    }
}
