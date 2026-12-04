//! Browser-local actor using Crossfire bounded SPSC try endpoints only.
//! No channel waits, blocking calls, Send futures, or Tokio runtime are required.
use crate::message_server::web::{BrowserHistory, StartupOptions};
use crate::message_server::{Before, ConversationId, Page};
use crossfire::{AsyncRx, AsyncTx, TryRecvError, TrySendError, spsc};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

const QUEUE_CAPACITY: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmitError {
    Full(Before),
    Closed(Before),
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
pub struct RuntimeEvent {
    pub request: Before,
    pub result: Result<Page, String>,
}

#[derive(Debug)]
struct Driver {
    history: BrowserHistory,
    requests: AsyncRx<spsc::Array<Before>>,
    events: AsyncTx<spsc::Array<RuntimeEvent>>,
}

#[derive(Debug)]
struct State {
    idle: Option<Driver>,
    closed: bool,
    failure: Option<String>,
}

pub struct MessageRuntime {
    requests: AsyncTx<spsc::Array<Before>>,
    events: AsyncRx<spsc::Array<RuntimeEvent>>,
    pending: HashSet<Before>,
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
    pub async fn start(options: StartupOptions, wake: impl Fn() + 'static) -> Result<Self, String> {
        let history = BrowserHistory::ready(&options).await?;
        let (requests, receiver) = spsc::bounded_async(QUEUE_CAPACITY);
        let (sender, events) = spsc::bounded_async(QUEUE_CAPACITY);
        Ok(Self {
            requests,
            events,
            pending: HashSet::new(),
            state: Rc::new(RefCell::new(State {
                idle: Some(Driver {
                    history,
                    requests: receiver,
                    events: sender,
                }),
                closed: false,
                failure: None,
            })),
            wake: Rc::new(wake),
        })
    }
    pub fn request_repaint(&self) {
        (self.wake)();
    }
    pub fn request(&mut self, request: Before) -> Result<(), String> {
        self.try_request(request).map_err(|error| error.to_string())
    }
    pub fn try_request(&mut self, request: Before) -> Result<(), SubmitError> {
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
        let driver = self.state.borrow_mut().idle.take();
        if let Some(driver) = driver {
            // Submission is synchronous; IndexedDB work must resume on the browser
            // event loop without blocking egui or requiring a Send executor.
            js_sys::futures::spawn_local(run(
                driver,
                Rc::clone(&self.state),
                Rc::clone(&self.wake),
            ));
        }
        Ok(())
    }
    pub fn try_recv(&mut self) -> Result<Option<RuntimeEvent>, String> {
        match self.events.try_recv() {
            Ok(event) => {
                self.pending.remove(&event.request);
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
        self.pending.iter().any(|r| r.conversation == conversation)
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
async fn run(mut driver: Driver, shared: Rc<RefCell<State>>, wake: Rc<dyn Fn()>) {
    loop {
        if shared.borrow().closed {
            return;
        }
        let request = match driver.requests.try_recv() {
            Ok(request) => request,
            Err(TryRecvError::Empty) => {
                shared.borrow_mut().idle = Some(driver);
                return;
            }
            Err(TryRecvError::Disconnected) => return,
        };
        let result = driver.history.before(request).await;
        if shared.borrow().closed {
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
