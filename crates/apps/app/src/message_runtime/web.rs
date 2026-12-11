//! Browser-local actor using Crossfire bounded SPSC try endpoints only.
//! No channel waits, blocking calls, Send futures, or Tokio runtime are required.
use crate::message_server::web::{BrowserHistory, StartupOptions};
use crate::message_server::{ConversationId, HistoryRequest, SendMessage};
use lib_bus::{BusReceiverAsync, LocalBus};
use lib_protocol::Identity;

mod events;
use crossfire::{AsyncRx, AsyncTx, TryRecvError, TrySendError, spsc};
pub use events::{
    DeliveryEvent, HistoryWindow, MessageReference, Notification, RuntimeEvent, RuntimeNotification,
};

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use rustc_hash::FxHashSet;

const QUEUE_CAPACITY: usize = 32;
const DELIVERY_CAPACITY: usize = 65;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmitError {
    Full(HistoryRequest),
    Closed(HistoryRequest),
}
impl std::fmt::Display for SubmitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Full(_) => "message runtime request queue full",
            Self::Closed(_) => "message runtime request queue closed",
        })
    }
}
impl std::error::Error for SubmitError {}

#[derive(Debug)]
struct Driver {
    history: BrowserHistory,
    sends: AsyncRx<spsc::Array<SendMessage>>,
    delivery: AsyncTx<spsc::Array<DeliveryEvent>>,
    restored: VecDeque<SendMessage>,
    restore_cursor: String,
    restore_done: bool,
    requests: AsyncRx<spsc::Array<HistoryRequest>>,
    events: AsyncTx<spsc::Array<RuntimeEvent>>,
}

#[derive(Debug)]
struct State {
    idle: Option<Driver>,
    closed: bool,
    failure: Option<String>,
    reserved: usize,
}

pub struct MessageRuntime {
    observers: LocalBus<RuntimeNotification>,
    sends: AsyncTx<spsc::Array<SendMessage>>,
    delivery: AsyncRx<spsc::Array<DeliveryEvent>>,
    requests: AsyncTx<spsc::Array<HistoryRequest>>,
    events: AsyncRx<spsc::Array<RuntimeEvent>>,
    pending: FxHashSet<HistoryRequest>,
    state: Rc<RefCell<State>>,
    wake: Rc<dyn Fn()>,
}
impl std::fmt::Debug for MessageRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MessageRuntime")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}
impl MessageRuntime {
    /// Register an independent consumer, not a pane. On disconnection the consumer
    /// MUST discard stale state, reload authoritative history/pending state, and
    /// resubscribe. Queued notifications may precede the gap; there is no replay.
    /// Reusing an identity replaces its subscription.
    pub fn subscribe(&mut self, identity: Identity) -> BusReceiverAsync<RuntimeNotification> {
        self.observers.subscribe(identity)
    }

    pub fn unsubscribe(&mut self, identity: Identity) -> bool {
        self.observers.unsubscribe(identity)
    }

    pub async fn start(options: StartupOptions, wake: impl Fn() + 'static) -> Result<Self, String> {
        let history = BrowserHistory::ready(&options).await?;
        let (requests, receiver) = spsc::bounded_async(QUEUE_CAPACITY);
        let (sender, events) = spsc::bounded_async(QUEUE_CAPACITY);
        let (sends, send_receiver) = spsc::bounded_async(QUEUE_CAPACITY);
        let (delivery_sender, delivery) = spsc::bounded_async(DELIVERY_CAPACITY);
        let runtime = Self {
            observers: LocalBus::new().map_err(|error| error.to_string())?,
            sends,
            delivery,
            requests,
            events,
            pending: FxHashSet::default(),
            state: Rc::new(RefCell::new(State {
                idle: Some(Driver {
                    history,
                    sends: send_receiver,
                    delivery: delivery_sender,
                    restored: VecDeque::new(),
                    restore_cursor: String::new(),
                    restore_done: false,
                    requests: receiver,
                    events: sender,
                }),
                closed: false,
                failure: None,
                reserved: 0,
            })),
            wake: Rc::new(wake),
        };
        runtime.kick();
        Ok(runtime)
    }
    fn kick(&self) {
        let driver = self.state.borrow_mut().idle.take();
        if let Some(driver) = driver {
            js_sys::futures::spawn_local(run(
                driver,
                Rc::clone(&self.state),
                Rc::clone(&self.wake),
            ));
        }
    }

    pub fn send_message(&mut self, request: SendMessage) -> Result<(), String> {
        {
            let mut state = self.state.borrow_mut();
            if state.closed {
                return Err("message runtime closed".into());
            }
            if state.reserved + 2 > DELIVERY_CAPACITY {
                return Err("message delivery queue full".into());
            }
            self.sends
                .try_send(request)
                .map_err(|error| error.to_string())?;
            state.reserved += 2;
        }
        self.kick();
        Ok(())
    }

    pub fn retry_message(&mut self, request: SendMessage) -> Result<(), String> {
        self.send_message(request)
    }

    pub fn try_recv_delivery(&mut self) -> Result<Option<DeliveryEvent>, String> {
        match self.delivery.try_recv() {
            Ok(event) => {
                self.state.borrow_mut().reserved -= 1;
                self.observers.publish(RuntimeNotification::from(&event));
                self.kick();
                Ok(Some(event))
            }
            Err(TryRecvError::Empty) if !self.state.borrow().closed => Ok(None),
            Err(_) => Err(self
                .state
                .borrow()
                .failure
                .as_deref()
                .unwrap_or("message runtime closed")
                .to_owned()),
        }
    }

    pub fn request_repaint(&self) {
        (self.wake)();
    }
    pub fn request(&mut self, request: impl Into<HistoryRequest>) -> Result<(), String> {
        self.try_request(request).map_err(|error| error.to_string())
    }
    pub fn try_request(&mut self, request: impl Into<HistoryRequest>) -> Result<(), SubmitError> {
        let request = request.into();
        if self.state.borrow().closed {
            return Err(SubmitError::Closed(request));
        }
        if self.pending.contains(&request) {
            return Ok(());
        }
        // Reserve completion space for every accepted request, including unread events.
        if self.pending.len() >= QUEUE_CAPACITY {
            return Err(SubmitError::Full(request));
        }
        match self.requests.try_send(request) {
            Ok(()) => {
                self.pending.insert(request);
            }
            Err(TrySendError::Full(request)) => return Err(SubmitError::Full(request)),
            Err(TrySendError::Disconnected(request)) => return Err(SubmitError::Closed(request)),
        }
        self.kick();
        Ok(())
    }
    pub fn try_recv(&mut self) -> Result<Option<RuntimeEvent>, String> {
        match self.events.try_recv() {
            Ok(event) => {
                self.pending.remove(&event.request);
                self.observers.publish(RuntimeNotification::from(&event));
                Ok(Some(event))
            }
            Err(TryRecvError::Empty) if !self.state.borrow().closed => Ok(None),
            Err(_) => Err(self
                .state
                .borrow()
                .failure
                .as_deref()
                .unwrap_or("message runtime closed")
                .to_owned()),
        }
    }
    pub fn is_pending(&self, conversation: ConversationId) -> bool {
        self.pending
            .iter()
            .any(|r| r.conversation() == conversation)
    }
}
impl Drop for MessageRuntime {
    fn drop(&mut self) {
        let mut state = self.state.borrow_mut();
        state.closed = true;
        state.idle.take();
        // An active transaction may still commit. Its task closes handles on return.
    }
}
fn fail(shared: &RefCell<State>, error: String) {
    let mut state = shared.borrow_mut();
    state.closed = true;
    state.failure = Some(error);
}

async fn run(mut driver: Driver, shared: Rc<RefCell<State>>, wake: Rc<dyn Fn()>) {
    loop {
        if shared.borrow().closed {
            let _ = driver.history.shutdown().await;
            return;
        }
        if !driver.restore_done
            && driver.restored.is_empty()
            && shared.borrow().reserved + 33 <= DELIVERY_CAPACITY
        {
            // Reserve before yielding: UI sends can reenter while IndexedDB is pending.
            shared.borrow_mut().reserved += 33;
            match driver.history.pending(&driver.restore_cursor).await {
                Ok((pending, cursor)) => {
                    driver.restore_done = pending.len() < 16;
                    driver.restore_cursor = cursor;
                    // Each restored send reserves Persisted plus one terminal event.
                    shared.borrow_mut().reserved -= 32 - pending.len() * 2;
                    driver
                        .restored
                        .extend(pending.iter().map(|p| p.request.clone()));
                    if let Err(error) = driver.delivery.try_send(DeliveryEvent::Restored(pending)) {
                        fail(
                            &shared,
                            format!("delivery completion invariant failed: {error}"),
                        );
                        wake();
                        return;
                    }
                    wake();
                }
                Err(error) => {
                    fail(&shared, error);
                    wake();
                    return;
                }
            }
        }
        let send = driver
            .restored
            .pop_front()
            .or_else(|| driver.sends.try_recv().ok());
        if let Some(request) = send {
            let conversation = request.conversation;
            let nonce = request.nonce;
            let result = match driver.history.persist(&request).await {
                Ok(()) => {
                    if let Err(error) = driver.delivery.try_send(DeliveryEvent::Persisted {
                        conversation,
                        nonce,
                    }) {
                        fail(
                            &shared,
                            format!("delivery completion invariant failed: {error}"),
                        );
                        wake();
                        return;
                    }
                    wake();
                    driver.history.send(request).await
                }
                Err(error) => {
                    shared.borrow_mut().reserved -= 1;
                    Err(error)
                }
            };
            if shared.borrow().closed {
                let _ = driver.history.shutdown().await;
                return;
            }
            let event = match result {
                Ok(ack) => DeliveryEvent::Accepted(ack),
                Err(error) => DeliveryEvent::Failed {
                    conversation,
                    nonce,
                    error,
                },
            };
            if let Err(error) = driver.delivery.try_send(event) {
                fail(
                    &shared,
                    format!("delivery completion invariant failed: {error}"),
                );
                wake();
                return;
            }
            wake();
            continue;
        }
        let request = match driver.requests.try_recv() {
            Ok(request) => request,
            Err(TryRecvError::Empty) => {
                shared.borrow_mut().idle = Some(driver);
                return;
            }
            Err(TryRecvError::Disconnected) => return,
        };
        let result = match request {
            HistoryRequest::Before(request) => driver.history.before(request).await,
            HistoryRequest::After(request) => driver.history.after(request).await,
        };
        if shared.borrow().closed {
            let _ = driver.history.shutdown().await;
            return;
        }
        if let Err(error) = driver.events.try_send(RuntimeEvent { request, result }) {
            let mut state = shared.borrow_mut();
            state.closed = true;
            state.failure = Some(format!(
                "message runtime completion invariant failed: {error}"
            ));
            drop(state);
            wake();
            return;
        }
        // User callback can reenter; no RefCell borrow is held.
        wake();
    }
}
