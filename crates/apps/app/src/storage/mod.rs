//! Native L2 cache. Payloads are opaque, versioned serialized bytes; sequence numbers
//! must come from the server, never from UUIDs or the UI's resident position.
//!
//! Poll `try_recv` from the coordinator, or await `recv` off the draw path. Keep
//! draining results while submitting work: result backpressure deliberately stalls
//! the worker rather than dropping acknowledgements. `Flush` is a FIFO commit
//! barrier; `Shutdown` closes the connection after earlier requests and acknowledges
//! closure. Dropping the handle is NOT an acknowledged flush. A cache miss says
//! nothing about remote coverage. Pending requests and server nonce mappings are
//! scoped to the same authenticated identity as message history.

mod repository;
#[cfg(test)]
mod tests;

use crossfire::{AsyncRx, AsyncTx, TryRecvError, TrySendError, spsc};
use lib_protocol::{bytes::Bytes, identifiers::MessageId};
use lib_sqlx::{AsDb, FixedBlob, FromDb, TryFromDb};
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

/// Fixed-width 32-byte scope key: tenant (16) || account (16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScopeKey(FixedBlob<32>);

impl From<CacheScope> for ScopeKey {
    fn from(scope: CacheScope) -> Self {
        let mut key = [0u8; 32];
        key[..16].copy_from_slice(&scope.tenant);
        key[16..].copy_from_slice(&scope.account);
        Self(FixedBlob(key))
    }
}

impl AsDb<FixedBlob<32>> for ScopeKey {
    fn as_db(self) -> FixedBlob<32> {
        self.0
    }
}

impl FromDb<FixedBlob<32>> for ScopeKey {
    fn from_db(value: FixedBlob<32>) -> Self {
        Self(value)
    }
}

/// Opaque, versioned serialized payload bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payload(pub Vec<u8>);

impl AsDb<Vec<u8>> for Payload {
    fn as_db(self) -> Vec<u8> {
        self.0
    }
}

impl FromDb<Vec<u8>> for Payload {
    fn from_db(value: Vec<u8>) -> Self {
        Self(value)
    }
}

/// Fixed-width 16-byte message ID key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageKey(FixedBlob<16>);

impl AsDb<FixedBlob<16>> for MessageKey {
    fn as_db(self) -> FixedBlob<16> {
        self.0
    }
}

impl FromDb<FixedBlob<16>> for MessageKey {
    fn from_db(value: FixedBlob<16>) -> Self {
        Self(value)
    }
}

impl<'q> sqlx::Encode<'q, sqlx::Sqlite> for Payload {
    fn encode_by_ref(
        &self,
        args: &mut <sqlx::Sqlite as sqlx::Database>::ArgumentBuffer,
    ) -> Result<sqlx::encode::IsNull, sqlx::error::BoxDynError> {
        <Vec<u8> as sqlx::Encode<sqlx::Sqlite>>::encode_by_ref(&self.0, args)
    }
}

/// Typed wrapper for a message sequence number assigned by the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Sequence(pub i64);

impl AsDb<i64> for Sequence {
    fn as_db(self) -> i64 {
        self.0
    }
}

impl FromDb<i64> for Sequence {
    fn from_db(value: i64) -> Self {
        Self(value)
    }
}

/// Typed wrapper for a revision number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Revision(pub i64);

impl AsDb<i64> for Revision {
    fn as_db(self) -> i64 {
        self.0
    }
}

impl FromDb<i64> for Revision {
    fn from_db(value: i64) -> Self {
        Self(value)
    }
}

/// Typed wrapper for a tombstone flag stored as 0 or 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tombstone(pub i64);

impl AsDb<i64> for Tombstone {
    fn as_db(self) -> i64 {
        self.0
    }
}

impl FromDb<i64> for Tombstone {
    fn from_db(value: i64) -> Self {
        Self(value)
    }
}

/// Typed wrapper for a payload version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayloadVersion(pub u16);

impl AsDb<i64> for PayloadVersion {
    fn as_db(self) -> i64 {
        self.0 as i64
    }
}

impl TryFromDb<i64> for PayloadVersion {
    type Error = StorageError;

    fn try_from_db(value: i64) -> Result<Self, Self::Error> {
        let v =
            u16::try_from(value).map_err(|_| StorageError::Invalid("stored payload version"))?;
        if v == 0 {
            return Err(StorageError::Invalid("stored payload version"));
        }
        Ok(Self(v))
    }
}

/// Persistent IDs, explicitly unrelated to `ConvKey::Channel.server_idx`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationId {
    Chat(u64),
    Channel { server_id: u64, channel_id: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub sequence: Sequence,
    pub id: MessageId,
}

#[derive(Debug, Clone)]
pub struct PendingMessage {
    pub conversation: ConversationId,
    pub nonce: MessageId,
    pub payload: Payload,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ServerAccept {
    pub conversation: ConversationId,
    pub nonce: MessageId,
    pub payload: Payload,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredMessage {
    pub id: MessageId,
    pub sequence: Sequence,
    pub revision: Revision,
    pub tombstone: Tombstone,
    pub payload_version: PayloadVersion,
    pub payload: Bytes,
}

#[derive(Debug)]
pub enum Command {
    PendingPut(PendingMessage),
    PendingList {
        after: i64,
        limit: u16,
    },
    PendingAck {
        conversation: ConversationId,
        nonce: MessageId,
        message: StoredMessage,
    },
    ServerAccept(ServerAccept),
    Write {
        conversation: ConversationId,
        messages: Vec<StoredMessage>,
    },
    Before {
        conversation: ConversationId,
        cursor: Option<Cursor>,
        limit: u16,
    },
    /// Ascending keyset page strictly after `cursor` (`None` — from the oldest message).
    After {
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
    Pending(Vec<(i64, PendingMessage)>),
    Accepted {
        nonce: MessageId,
        message: StoredMessage,
    },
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
