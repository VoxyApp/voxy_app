use super::{
    CacheScope, Command, ConversationId, Cursor, DatabaseLocation, MAX_BATCH_BYTES,
    MAX_BATCH_MESSAGES, MAX_PAGE_MESSAGES, MAX_PAYLOAD_BYTES, StorageError, StoredMessage,
};
use lib_protocol::identifiers::{IdUuid, MessageId};
use lib_sqlx::sqlx::{
    self, Connection, Executor, SqliteConnection,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous},
};
use std::str::FromStr;

#[derive(Debug, lib_sqlx::Repo)]
#[table("messages")]
#[pk(scope, kind, server_id, channel_id, message_id)]
#[repo(backend = "sqlite", scoped, revisioned)]
struct DbMessage {
    scope: Vec<u8>,
    kind: i64,
    server_id: i64,
    channel_id: i64,
    message_id: Vec<u8>,
    sequence: i64,
    revision: i64,
    tombstone: i64,
    payload_version: i64,
    payload: Vec<u8>,
}

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

pub(super) struct Repository {
    connection: SqliteConnection,
    // Fixed-width concatenation retains both authenticated identity components.
    scope: [u8; 32],
}

pub(super) fn validate(command: &Command) -> Result<(), StorageError> {
    match command {
        Command::Write { messages, .. } => {
            if messages.is_empty() || messages.len() > MAX_BATCH_MESSAGES {
                return Err(StorageError::Invalid("batch count"));
            }
            let bytes = messages
                .iter()
                .try_fold(0usize, |total, message| {
                    total.checked_add(message.payload.len())
                })
                .ok_or(StorageError::Invalid("batch size overflow"))?;
            if bytes > MAX_BATCH_BYTES {
                return Err(StorageError::Invalid("batch bytes"));
            }
            if messages.iter().any(|message| {
                message.payload.len() > MAX_PAYLOAD_BYTES
                    || message.payload_version == 0
                    || message.sequence < 0
                    || message.revision < 0
            }) {
                return Err(StorageError::Invalid("message payload"));
            }
            Ok(())
        }
        Command::Before { limit, .. } if *limit == 0 || *limit > MAX_PAGE_MESSAGES => {
            Err(StorageError::Invalid("page limit"))
        }
        _ => Ok(()),
    }
}

impl Repository {
    pub(super) async fn open(
        location: DatabaseLocation,
        scope: CacheScope,
    ) -> Result<Self, StorageError> {
        let options = match location {
            DatabaseLocation::Memory => SqliteConnectOptions::from_str("sqlite::memory:")?,
            DatabaseLocation::File(path) => SqliteConnectOptions::new()
                .filename(path)
                .create_if_missing(true),
        }
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Full);
        let mut connection = SqliteConnection::connect_with(&options).await?;
        // SQLx's direct connection entry avoids the Acquire higher-ranked lifetime
        // limitation when initialization runs inside a spawned Send future.
        let mut initialization = connection.begin_with("BEGIN IMMEDIATE").await?;
                MIGRATOR
                    .run_direct(None, &mut *initialization, false)
                    .await?;
                initialization.commit().await?;
        let mut identity = [0; 32];
        identity[..16].copy_from_slice(&scope.tenant);
        identity[16..].copy_from_slice(&scope.account);
        Ok(Self {
            connection,
            scope: identity,
        })
    }

    pub(super) async fn execute(
        &mut self,
        command: Command,
    ) -> Result<super::Completion, StorageError> {
        validate(&command)?;
        match command {
            Command::Write {
                conversation,
                messages,
            } => {
                self.write(conversation, messages).await?;
                Ok(super::Completion::Written)
            }
            Command::Before {
                conversation,
                cursor,
                limit,
            } => Ok(super::Completion::Page(
                self.before(conversation, cursor, limit).await?,
            )),
            Command::Flush => {
                self.connection
                    .execute("PRAGMA wal_checkpoint(PASSIVE)")
                    .await?;
                Ok(super::Completion::Flushed)
            }
            Command::Shutdown => Err(StorageError::Invalid("shutdown is owned by worker")),
        }
    }

    async fn write(
        &mut self,
        conversation: ConversationId,
        messages: Vec<StoredMessage>,
    ) -> Result<(), StorageError> {
        let (kind, server_id, channel_id) = conversation_key(conversation);
        let mut transaction = self.connection.begin().await?;
        // Same-revision conflicts converge independent of arrival order: tombstone,
        // then version, payload bytes and sequence win lexicographically. This
        // arbitrary canonicalization is NOT protocol authority. Deleted
        // IDs cannot be resurrected, even by a later live revision.
        for message in messages {
            DbMessage::scoped(&mut *transaction, self.scope.as_slice())
                .upsert_revision(NewDbMessage {
                    scope: self.scope.as_slice(),
                    kind,
                    server_id,
                    channel_id,
                    message_id: message.id.as_bytes(),
                    sequence: message.sequence,
                    revision: message.revision,
                    tombstone: i64::from(message.tombstone),
                    payload_version: i64::from(message.payload_version),
                    payload: message.payload.as_ref(),
                })
                .await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    async fn before(
        &mut self,
        conversation: ConversationId,
        cursor: Option<Cursor>,
        limit: u16,
    ) -> Result<Vec<StoredMessage>, StorageError> {
        if limit == 0 || limit > MAX_PAGE_MESSAGES {
            return Err(StorageError::Invalid("page limit"));
        }
        let (kind, server_id, channel_id) = conversation_key(conversation);
        let rows = DbMessage::scoped(&mut self.connection, self.scope.as_slice())
            .before_in_scope(
                kind,
                server_id,
                channel_id,
                cursor.as_ref().map(|c| c.sequence),
                cursor.as_ref().map(|c| c.id.as_bytes()),
                i64::from(limit),
                MAX_PAYLOAD_BYTES as i64,
                MAX_BATCH_BYTES as i64,
            )
            .await?;
        // SQL suppresses oversized blobs before SQLx can allocate them. Validate
        // the original lengths before decoding; never return a truncated page.
        let mut page_bytes = 0usize;
        for row in &rows {
            let bytes = usize::try_from(row.payload_bytes)
                .map_err(|_| StorageError::Invalid("stored payload length"))?;
            if bytes > MAX_PAYLOAD_BYTES || row.payload_type != "blob" {
                return Err(StorageError::Invalid("stored payload"));
            }
            page_bytes = page_bytes
                .checked_add(bytes)
                .ok_or(StorageError::Invalid("page bytes"))?;
            if page_bytes > MAX_BATCH_BYTES {
                return Err(StorageError::Invalid("page bytes"));
            }
        }
        let mut messages = rows
            .into_iter()
            .map(decode_row)
            .collect::<Result<Vec<_>, _>>()?;
        messages.reverse();
        Ok(messages)
    }

    pub(super) async fn close(self) -> Result<(), StorageError> {
        self.connection.close().await.map_err(Into::into)
    }
}

fn conversation_key(conversation: ConversationId) -> (i64, i64, i64) {
    match conversation {
        ConversationId::Chat(id) => (0, 0, id as i64),
        ConversationId::Channel {
            server_id,
            channel_id,
        } => (1, server_id as i64, channel_id as i64),
    }
}

fn decode_row(row: DbMessagePageRow) -> Result<StoredMessage, StorageError> {
    let id = uuid_message_id(&row.message_id)?;
    let sequence: i64 = row.sequence;
    let revision: i64 = row.revision;
    let tombstone: i64 = row.tombstone;
    let payload_version = u16::try_from(row.payload_version)
        .map_err(|_| StorageError::Invalid("stored payload version"))?;
    if sequence < 0 || revision < 0 || !(0..=1).contains(&tombstone) || payload_version == 0 {
        return Err(StorageError::Invalid("stored message metadata"));
    }
    Ok(StoredMessage {
        id,
        sequence,
        revision,
        tombstone: tombstone == 1,
        payload_version,
        payload: row.payload.into(),
    })
}

fn uuid_message_id(bytes: &[u8]) -> Result<MessageId, StorageError> {
    let bytes: [u8; 16] = bytes
        .try_into()
        .map_err(|_| StorageError::Invalid("stored message UUID"))?;
    Ok(MessageId::from_bytes(bytes))
}

#[cfg(test)]
mod rollback_tests {
    use super::*;

    const SCOPE: CacheScope = CacheScope {
        tenant: [1; 16],
        account: [2; 16],
    };

    #[tokio::test]
    async fn corrupt_rows_and_oversized_pages_fail_explicitly() {
        let mut repository = Repository::open(DatabaseLocation::Memory, SCOPE)
            .await
            .unwrap();
        repository.connection.execute("INSERT INTO messages VALUES (X'0101010101010101010101010101010102020202020202020202020202020202', 0, 0, 1, zeroblob(16), 1, 1, 0, 1, X'01')").await.unwrap();
        for (invalid_sql, valid_sql) in [
            (
                "UPDATE messages SET sequence=-1",
                "UPDATE messages SET sequence=1",
            ),
            (
                "UPDATE messages SET revision=-1",
                "UPDATE messages SET revision=1",
            ),
            (
                "UPDATE messages SET tombstone=2",
                "UPDATE messages SET tombstone=0",
            ),
            (
                "UPDATE messages SET tombstone=-1",
                "UPDATE messages SET tombstone=0",
            ),
            (
                "UPDATE messages SET payload_version=65536",
                "UPDATE messages SET payload_version=1",
            ),
            (
                "UPDATE messages SET payload_version=-1",
                "UPDATE messages SET payload_version=1",
            ),
            (
                "UPDATE messages SET payload_version=0",
                "UPDATE messages SET payload_version=1",
            ),
            (
                "UPDATE messages SET message_id=X'01'",
                "UPDATE messages SET message_id=zeroblob(16)",
            ),
            (
                "UPDATE messages SET payload=zeroblob(262145)",
                "UPDATE messages SET payload=X'01'",
            ),
            (
                "UPDATE messages SET payload='text'",
                "UPDATE messages SET payload=X'01'",
            ),
        ] {
            sqlx::query(invalid_sql)
                .execute(&mut repository.connection)
                .await
                .unwrap();
            assert!(
                repository
                    .before(ConversationId::Chat(1), None, 128)
                    .await
                    .is_err(),
                "accepted corrupt row: {invalid_sql}"
            );
            sqlx::query(valid_sql)
                .execute(&mut repository.connection)
                .await
                .unwrap();
        }
        assert_eq!(
            repository
                .before(ConversationId::Chat(1), None, 128)
                .await
                .unwrap()
                .len(),
            1
        );
        let messages = (1..=17).map(|id| StoredMessage {
            id: MessageId::from_u128(id),
            sequence: 2,
            revision: 1,
            tombstone: false,
            payload_version: 1,
            payload: vec![0; MAX_PAYLOAD_BYTES].into(),
        });
        // Individually legal writes accumulate a page exceeding the reply budget.
        for message in messages {
            repository
                .write(ConversationId::Chat(1), vec![message])
                .await
                .unwrap();
        }
        assert!(matches!(
            repository.before(ConversationId::Chat(1), None, 128).await,
            Err(StorageError::Invalid("page bytes"))
        ));
        assert!(matches!(
            repository
                .before(
                    ConversationId::Chat(1),
                    Some(Cursor {
                        sequence: 3,
                        id: MessageId::nil()
                    }),
                    128
                )
                .await,
            Err(StorageError::Invalid("page bytes"))
        ));
        repository.close().await.unwrap();
    }

    #[tokio::test]
    async fn unsupported_schema_is_rejected_without_ddl() {
        let path = std::env::temp_dir().join(format!("voxy-schema-{}.sqlite", MessageId::new_v4()));
        let mut repository = Repository::open(DatabaseLocation::File(path.to_owned()), SCOPE)
            .await
            .unwrap();
        repository
            .connection
            .execute("UPDATE _sqlx_migrations SET version=99")
            .await
            .unwrap();
        repository
            .connection
            .execute("DROP TABLE messages")
            .await
            .unwrap();
        repository.close().await.unwrap();
        assert!(matches!(
            Repository::open(DatabaseLocation::File(path.to_owned()), SCOPE).await,
            Err(StorageError::Migration(error)) if matches!(*error, sqlx::migrate::MigrateError::VersionMissing(99))
        ));
        let mut connection =
            SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&path))
                .await
                .unwrap();
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM sqlite_master WHERE name='messages'")
                .fetch_one(&mut connection)
                .await
                .unwrap();
        assert_eq!(count, 0);
        connection.close().await.unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn failed_schema_initialization_rolls_back_marker_and_ddl() {
        let path = std::env::temp_dir().join(format!("voxy-schema-{}.sqlite", MessageId::new_v4()));
        let mut connection = SqliteConnection::connect_with(
            &SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        connection
            .execute("CREATE TABLE messages (wrong_column INTEGER)")
            .await
            .unwrap();
        connection.close().await.unwrap();
        assert!(
            Repository::open(DatabaseLocation::File(path.to_owned()), SCOPE)
                .await
                .is_err()
        );
        let mut connection =
            SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&path))
                .await
                .unwrap();
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM sqlite_master WHERE name='_sqlx_migrations'")
                .fetch_one(&mut connection)
                .await
                .unwrap();
        assert_eq!(count, 0);
        connection.execute("DROP TABLE messages").await.unwrap();
        connection.close().await.unwrap();
        let (first, second) = tokio::join!(
            Repository::open(DatabaseLocation::File(path.to_owned()), SCOPE),
            Repository::open(DatabaseLocation::File(path.to_owned()), SCOPE),
        );
        first.unwrap().close().await.unwrap();
        second.unwrap().close().await.unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn database_failure_rolls_back_the_entire_batch() {
        let scope = CacheScope {
            tenant: [1; 16],
            account: [2; 16],
        };
        let mut repository = Repository::open(DatabaseLocation::Memory, scope)
            .await
            .unwrap();
        repository.connection.execute("CREATE TRIGGER reject_second BEFORE INSERT ON messages WHEN NEW.sequence = 2 BEGIN SELECT RAISE(ABORT, 'rejected entry'); END").await.unwrap();
        let messages = (1..=2)
            .map(|sequence| StoredMessage {
                id: MessageId::from_u128(sequence as u128),
                sequence,
                revision: 1,
                tombstone: false,
                payload_version: 1,
                payload: lib_protocol::bytes::Bytes::from_static(b"serialized"),
            })
            .collect();
        let result = repository
            .execute(Command::Write {
                conversation: ConversationId::Chat(1),
                messages,
            })
            .await;
        assert!(matches!(result, Err(StorageError::Database(_))));
        assert!(
            repository
                .before(ConversationId::Chat(1), None, 2)
                .await
                .unwrap()
                .is_empty()
        );
        repository.close().await.unwrap();
    }
}
