//! Native L2 cache. Payloads are opaque, versioned serialized bytes; sequence numbers
//! must come from the server, never from UUIDs or the UI's resident position.
//!
//! Poll `try_recv` from the coordinator, or await `recv` off the draw path. Keep
//! draining results while submitting work: result backpressure deliberately stalls
//! the worker rather than dropping acknowledgements. `Flush` is a FIFO commit
//! barrier; `Shutdown` closes the connection after earlier requests and acknowledges
//! closure. Dropping the handle is NOT an acknowledged flush. A cache miss says
//! nothing about remote coverage. This is not a durable outbound-message outbox.

mod repository;
#[cfg(test)]
mod tests;

use crossfire::{AsyncRx, AsyncTx, TryRecvError, TrySendError, spsc};
use lib_protocol::{bytes::Bytes, identifiers::MessageId};
use std::{fmt, path::PathBuf};

pub const MAX_BATCH_MESSAGES: usize = 256;
pub const MAX_PAYLOAD_BYTES: usize = 256 * 1024;
pub const MAX_BATCH_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_PAGE_MESSAGES: u16 = 128;
pub const MAX_QUEUE_CAPACITY: usize = 64;

/// Trusted authenticated scope, fixed at worker creation, not supplied per request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheScope {
    pub tenant: [u8; 16],
    pub account: [u8; 16],
}

/// Persistent IDs, explicitly unrelated to `ConvKey::Channel.server_idx`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationId {
    Chat(u64),
    Channel { server_id: u64, channel_id: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub sequence: i64,
    pub id: MessageId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredMessage {
    pub id: MessageId,
    pub sequence: i64,
    pub revision: i64,
    pub tombstone: bool,
    pub payload_version: u16,
    pub payload: Bytes,
}

#[derive(Debug)]
pub enum Command {
    Write {
        conversation: ConversationId,
        messages: Vec<StoredMessage>,
    },
    Before {
        conversation: ConversationId,
        cursor: Option<Cursor>,
        limit: u16,
    },
    Flush,
    Shutdown,
}

#[derive(Debug)]
pub struct Request {
    pub id: u64,
    pub command: Command,
}

#[derive(Debug)]
pub enum Completion {
    /// Includes tombstones so consumers can invalidate stale L1 entries.
    Page(Vec<StoredMessage>),
    Written,
    Flushed,
    Shutdown,
}

#[derive(Debug)]
pub enum Event {
    Ready {
        session: u64,
    },
    Failed {
        session: u64,
        error: StorageError,
    },
    Completed {
        session: u64,
        request_id: u64,
        result: Result<Completion, StorageError>,
    },
}

#[derive(Debug)]
pub enum StorageError {
    Invalid(&'static str),
    Database(lib_sqlx::sqlx::Error),
    Migration(Box<lib_sqlx::sqlx::migrate::MigrateError>),
    Closed,
    NoRuntime,
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(reason) => write!(f, "invalid cache request: {reason}"),
            Self::Database(error) => write!(f, "SQLite cache: {error}"),
            Self::Migration(error) => write!(f, "SQLite cache migration: {error}"),
            Self::Closed => f.write_str("cache result channel closed"),
            Self::NoRuntime => f.write_str("cache requires an active Tokio runtime"),
        }
    }
}
impl std::error::Error for StorageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(error) => Some(error),
            Self::Migration(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}
impl From<lib_sqlx::sqlx::Error> for StorageError {
    fn from(error: lib_sqlx::sqlx::Error) -> Self {
        Self::Database(error)
    }
}

impl From<lib_sqlx::sqlx::migrate::MigrateError> for StorageError {
    fn from(error: lib_sqlx::sqlx::migrate::MigrateError) -> Self {
        Self::Migration(Box::new(error))
    }
}

#[derive(Debug)]
pub enum DatabaseLocation {
    File(PathBuf),
    Memory,
}

/// Validation and backpressure failures retain ownership of the request.
#[derive(Debug)]
pub enum SubmitError {
    Full(Request),
    Closed(Request),
    Invalid {
        request: Request,
        error: StorageError,
    },
}

/// Queue errors return the exact owned request; the caller must retry or cancel it.
#[derive(Debug)]
pub struct MessageCache {
    commands: AsyncTx<spsc::Array<Request>>,
    results: AsyncRx<spsc::Array<Event>>,
    shutting_down: bool,
}

impl MessageCache {
    /// Returns before opening SQLite. Wait for `Ready`/`Failed` before submitting.
    pub fn start(
        location: DatabaseLocation,
        scope: CacheScope,
        session: u64,
        capacity: usize,
    ) -> Result<Self, StorageError> {
        if !(1..=MAX_QUEUE_CAPACITY).contains(&capacity) {
            return Err(StorageError::Invalid("queue capacity"));
        }
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| StorageError::NoRuntime)?;
        let (commands, receiver) = spsc::bounded_async(capacity);
        let (sender, results) = spsc::bounded_async(capacity);
        runtime.spawn(run(location, scope, session, receiver, sender));
        Ok(Self {
            commands,
            results,
            shutting_down: false,
        })
    }

    pub fn try_submit(&mut self, request: Request) -> Result<(), SubmitError> {
        if self.shutting_down {
            return Err(SubmitError::Closed(request));
        }
        if let Err(error) = repository::validate(&request.command) {
            return Err(SubmitError::Invalid { request, error });
        }
        let shutdown = matches!(request.command, Command::Shutdown);
        match self.commands.try_send(request) {
            Ok(()) => {
                self.shutting_down = shutdown;
                Ok(())
            }
            Err(TrySendError::Full(request)) => Err(SubmitError::Full(request)),
            Err(TrySendError::Disconnected(request)) => Err(SubmitError::Closed(request)),
        }
    }

    pub fn try_recv(&mut self) -> Result<Event, TryRecvError> {
        self.results.try_recv()
    }

    pub async fn recv(&mut self) -> Result<Event, StorageError> {
        self.results.recv().await.map_err(|_| StorageError::Closed)
    }
}

async fn run(
    location: DatabaseLocation,
    scope: CacheScope,
    session: u64,
    mut commands: AsyncRx<spsc::Array<Request>>,
    mut results: AsyncTx<spsc::Array<Event>>,
) {
    let mut repository = match repository::Repository::open(location, scope).await {
        Ok(repository) => repository,
        Err(error) => {
            let _ = results.send(Event::Failed { session, error }).await;
            return;
        }
    };
    // Even if the consumer disappears, drain already accepted writes before close.
    let _ = results.send(Event::Ready { session }).await;
    while let Ok(request) = commands.recv().await {
        let shutdown = matches!(request.command, Command::Shutdown);
        if shutdown {
            drop(commands);
            let result = repository.close().await.map(|()| Completion::Shutdown);
            let _ = results
                .send(Event::Completed {
                    session,
                    request_id: request.id,
                    result,
                })
                .await;
            return;
        }
        let result = repository.execute(request.command).await;
        let _ = results
            .send(Event::Completed {
                session,
                request_id: request.id,
                result,
            })
            .await;
    }
    let _ = repository.close().await;
}
