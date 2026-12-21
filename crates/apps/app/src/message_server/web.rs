//! Browser persistence. L2 and L3 never share a database or an in-memory fallback.
//! Scope is intentionally demo-only: tenant/account are both [1; 16], not auth.
use super::storage::{self, MessageStorage};
use super::{
    After, Before, ConversationId, Cursor, LATEST_SEQUENCE, MessageDto, PAGE_SIZE, PAYLOAD_VERSION,
    Page, PendingMessage, SendAck, SendMessage,
};
use lib_protocol::{
    codec,
    identifiers::{IdUuid, MessageId},
};
use lib_utils::runtime::tokio;
use serde::Deserialize;

#[path = "indexed_db.rs"]
mod indexed_db;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

const MAX_PAYLOAD_BYTES: usize = 256 * 1024;
const MAX_PAGE_BYTES: usize = 4 * 1024 * 1024;
// Demo identity only, matching native tenant/account [1; 16]. Not authentication.
const DEMO_SCOPE: &str =
    "v1:tenant:01010101010101010101010101010101:account:01010101010101010101010101010101";

/// Query parameters are read once by startup; `data-dir` is a namespace, not a path.
/// The fixed tenant/account scope below is a demo fixture, not an identity boundary.
#[derive(Debug, Deserialize)]
pub struct StartupOptions {
    pub namespace: String,
    pub reset_client: bool,
    pub reset_server: bool,
}

impl StartupOptions {
    pub fn from_location() -> Result<Self, String> {
        indexed_db::startup_options()
    }
}

#[derive(Debug)]
struct Database(indexed_db::Database);

struct Row {
    sequence: i64,
    id: MessageId,
    revision: i64,
    version: u16,
    tombstone: u8,
    payload: Vec<u8>,
}

impl Database {
    async fn open(namespace: &str, role: &str, reset: bool) -> Result<Self, String> {
        if namespace.is_empty() || namespace.len() > 1024 {
            return Err("invalid IndexedDB namespace".into());
        }
        // Keep the identity so schema v3 rejects old databases instead of silently bypassing them.
        let name = format!("voxy.messages.v1:{namespace}:{role}");
        indexed_db::Database::open(&name, reset).await.map(Self)
    }

    async fn resolve_latest(&self, mut request: Before) -> Result<Before, String> {
        if request.cursor.is_none() {
            let latest = self.0.latest(&scope(request.conversation)).await? as f64;
            if !latest.is_finite()
                || latest.fract() != 0.0
                || !(1.0..9_007_199_254_740_991.0).contains(&latest)
            {
                return Err("invalid latest sequence".into());
            }
            request.cursor = Some(Cursor {
                sequence: latest as i64 + 1,
                id: MessageId::new_v4(),
            });
        }
        Ok(request)
    }

    async fn read(&self, request: Before) -> Result<Vec<MessageDto>, String> {
        let (start, end) = bounds(request)?;
        self.read_range(request.conversation, start, end).await
    }

    /// Строки с `sequence` в `[start, end)` по возрастанию, с полной проверкой метаданных.
    async fn read_range(
        &self,
        conversation: ConversationId,
        start: i64,
        end: i64,
    ) -> Result<Vec<MessageDto>, String> {
        let rows = self.0.read(&scope(conversation), start, end).await?;
        if rows.len() > usize::from(PAGE_SIZE) {
            return Err("IndexedDB page exceeds message limit".into());
        }
        let mut bytes = 0;
        let mut messages = Vec::with_capacity(rows.len());
        for row in rows {
            bytes += row.payload.len();
            if row.payload.len() > MAX_PAYLOAD_BYTES || bytes > MAX_PAGE_BYTES {
                return Err("IndexedDB payload/page exceeds byte limit".into());
            }
            let dto: MessageDto = codec::decode(&row.payload).map_err(|e| e.to_string())?;
            if dto.sequence != row.sequence
                || dto.version != PAYLOAD_VERSION
                || dto.revision < 1
                || row.version != dto.version
                || row.revision != dto.revision
                || row.id != dto.message.id
                || row.tombstone != 0
            {
                return Err("IndexedDB message metadata mismatch or unsupported version".into());
            }
            messages.push(dto);
        }
        if messages.iter().any(|m| !(start..end).contains(&m.sequence))
            || messages.windows(2).any(|w| w[0].sequence >= w[1].sequence)
        {
            return Err("IndexedDB returned invalid message order/range".into());
        }
        Ok(messages)
    }

    async fn write(
        &self,
        conversation: ConversationId,
        messages: &[MessageDto],
        insert_only: bool,
    ) -> Result<(), String> {
        if messages.len() > usize::from(PAGE_SIZE) {
            return Err("IndexedDB page exceeds message limit".into());
        }
        let mut bytes = 0;
        let rows = messages
            .iter()
            .map(|message| {
                let payload = codec::encode(message).map_err(|e| e.to_string())?;
                bytes += payload.len();
                if payload.len() > MAX_PAYLOAD_BYTES
                    || bytes > MAX_PAGE_BYTES
                    || !(1..9_007_199_254_740_991).contains(&message.sequence)
                    || message.version != PAYLOAD_VERSION
                    || message.revision < 1
                {
                    return Err("invalid IndexedDB payload or byte limit".into());
                }
                Ok(Row {
                    sequence: message.sequence,
                    id: message.message.id,
                    revision: message.revision,
                    version: message.version,
                    tombstone: 0,
                    payload,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        self.0
            .write(&scope(conversation), rows, insert_only)
            .await?;
        Ok(())
    }
}

impl Database {
    async fn persist_pending(
        &self,
        request: &SendMessage,
        error: Option<String>,
    ) -> Result<(), String> {
        let payload = codec::encode(request).map_err(|e| e.to_string())?;
        let error = error.map(|text| {
            let utf16: Vec<u16> = text.encode_utf16().take(1024).collect();
            String::from_utf16_lossy(&utf16)
        });
        self.0
            .put_pending(indexed_db::PendingRow {
                account: DEMO_SCOPE.to_owned(),
                scope: scope(request.conversation),
                nonce: request.nonce.to_string(),
                payload,
                error,
            })
            .await?;
        Ok(())
    }

    async fn promote_ack(&self, ack: &SendAck) -> Result<(), String> {
        let row = &ack.message;
        let row = Row {
            sequence: row.sequence,
            id: row.message.id,
            revision: row.revision,
            version: row.version,
            tombstone: 0,
            payload: codec::encode(row).map_err(|e| e.to_string())?,
        };
        self.0
            .promote(
                DEMO_SCOPE,
                &scope(ack.conversation),
                &ack.nonce.to_string(),
                row,
            )
            .await?;
        Ok(())
    }

    async fn pending(&self, after: &str) -> Result<(Vec<PendingMessage>, String), String> {
        let (rows, cursor) = self.0.pending(DEMO_SCOPE, after).await?;
        let pending = rows
            .into_iter()
            .map(|row| {
                let request: SendMessage =
                    codec::decode(&row.payload).map_err(|e| e.to_string())?;
                if row.scope != scope(request.conversation)
                    || row.nonce != request.nonce.to_string()
                {
                    return Err("pending metadata mismatch".into());
                }
                Ok(PendingMessage {
                    request,
                    error: row.error,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok((pending, cursor))
    }

    async fn send(&self, request: &SendMessage) -> Result<SendAck, String> {
        // Keep the original body for nonce conflict detection; canonical ID differs.
        let mut canonical = request.message.clone();
        canonical.id = MessageId::new_v4();
        let body = codec::encode(&request.message).map_err(|e| e.to_string())?;
        let payload = self
            .0
            .send(
                &scope(request.conversation),
                &request.nonce.to_string(),
                body,
                canonical,
            )
            .await?;
        let message: MessageDto = codec::decode(&payload).map_err(|e| e.to_string())?;
        Ok(SendAck {
            conversation: request.conversation,
            nonce: request.nonce,
            message,
        })
    }
}

impl super::storage::MessageStorage for Database {
    type RecoveryCursor = String;

    async fn before(&mut self, request: Before) -> Result<Vec<MessageDto>, String> {
        let request = self.resolve_latest(request).await?;
        self.read(request).await
    }

    async fn after(&mut self, request: After) -> Result<Vec<MessageDto>, String> {
        let (start, end) = after_bounds(request)?;
        self.read_range(request.conversation, start, end).await
    }

    async fn write(
        &mut self,
        conversation: ConversationId,
        messages: &[MessageDto],
        insert_only: bool,
    ) -> Result<(), String> {
        Database::write(self, conversation, messages, insert_only).await
    }

    async fn put_pending(&mut self, pending: &PendingMessage) -> Result<(), String> {
        self.persist_pending(&pending.request, pending.error.clone())
            .await
    }

    async fn pending(&mut self, after: &String) -> Result<(Vec<PendingMessage>, String), String> {
        Database::pending(self, after).await
    }

    async fn promote(&mut self, ack: &SendAck) -> Result<(), String> {
        self.promote_ack(ack).await
    }

    async fn accept(&mut self, request: &SendMessage) -> Result<SendAck, String> {
        self.send(request).await
    }

    async fn shutdown(&mut self) -> Result<(), String> {
        self.0.close();
        Ok(())
    }
}

impl crate::message_server::MessageServer for FakeMessageServer {
    async fn send(&mut self, request: SendMessage) -> Result<SendAck, String> {
        self.database.accept(&request).await
    }
    async fn before(&mut self, request: Before) -> Result<Page, String> {
        FakeMessageServer::before(self, request).await
    }
    async fn after(&mut self, request: After) -> Result<Page, String> {
        FakeMessageServer::after(self, request).await
    }
}

pub(crate) fn scope(conversation: ConversationId) -> String {
    match conversation {
        ConversationId::Chat(id) => format!("{DEMO_SCOPE}:chat:{id}"),
        ConversationId::Channel {
            server_id,
            channel_id,
        } => format!("{DEMO_SCOPE}:channel:{server_id}:{channel_id}"),
    }
}

fn bounds(request: Before) -> Result<(i64, i64), String> {
    let end = request.cursor.map_or(LATEST_SEQUENCE + 1, |c| c.sequence);
    if !(1..=9_007_199_254_740_991).contains(&end) {
        return Err("cursor outside fake server history".into());
    }
    Ok(((end - i64::from(PAGE_SIZE)).max(1), end))
}

/// Диапазон sequence `[start, end)` страницы строго после курсора.
fn after_bounds(request: After) -> Result<(i64, i64), String> {
    let start = request
        .cursor
        .sequence
        .checked_add(1)
        .filter(|start| (1..=9_007_199_254_740_991 - i64::from(PAGE_SIZE)).contains(start))
        .ok_or_else(|| "cursor outside fake server history".to_string())?;
    Ok((start, start + i64::from(PAGE_SIZE)))
}

fn js_error(error: JsValue) -> String {
    if let Some(error) = error.dyn_ref::<js_sys::Error>() {
        return format!("IndexedDB/browser: {}", error.message());
    }
    format!(
        "IndexedDB/browser: {}",
        error.as_string().unwrap_or_else(|| format!("{error:?}"))
    )
}

#[derive(Debug)]
pub struct FakeMessageServer {
    database: Database,
}

impl FakeMessageServer {
    pub async fn ready(options: &StartupOptions) -> Result<Self, String> {
        Ok(Self {
            database: Database::open(&options.namespace, "server", options.reset_server).await?,
        })
    }

    pub async fn send(&mut self, request: &SendMessage) -> Result<SendAck, String> {
        self.database.accept(request).await
    }

    pub async fn before(&mut self, request: Before) -> Result<Page, String> {
        tokio::time::sleep(std::time::Duration::from_millis(
            crate::message_server::storage::network_latency_ms(),
        ))
        .await;
        storage::history(&mut self.database, request).await
    }

    pub async fn after(&mut self, request: After) -> Result<Page, String> {
        tokio::time::sleep(std::time::Duration::from_millis(
            crate::message_server::storage::network_latency_ms(),
        ))
        .await;
        storage::history_after(&mut self.database, request).await
    }
}

/// One browser driver owns both handles. No UI or storage-worker types cross it.
#[derive(Debug)]
pub struct BrowserHistory {
    client: Database,
    server: FakeMessageServer,
}

impl BrowserHistory {
    pub async fn ready(options: &StartupOptions) -> Result<Self, String> {
        // Resetting L3 also invalidates L2; otherwise old random IDs could survive.
        let client = Database::open(
            &options.namespace,
            "client",
            options.reset_client || options.reset_server,
        )
        .await?;
        let server = FakeMessageServer::ready(options).await?;
        Ok(Self { client, server })
    }

    pub async fn persist(&mut self, request: &SendMessage) -> Result<(), String> {
        // Persistence owns serialized bytes; the runtime retains its send request.
        self.client
            .put_pending(&PendingMessage {
                request: request.clone(),
                error: None,
            })
            .await
    }

    pub async fn send(&mut self, request: SendMessage) -> Result<SendAck, String> {
        // The server consumes a copy; policy retains the original durable body.
        let remote = crate::message_server::MessageServer::send(&mut self.server, request.clone());
        storage::send(&mut self.client, request, remote).await
    }

    pub async fn pending(&mut self, after: &str) -> Result<(Vec<PendingMessage>, String), String> {
        MessageStorage::pending(&mut self.client, &after.to_owned()).await
    }

    pub async fn before(&mut self, request: Before) -> Result<Page, String> {
        storage::load(&mut self.client, &mut self.server, request).await
    }

    pub async fn after(&mut self, request: After) -> Result<Page, String> {
        storage::load_after(&mut self.client, &mut self.server, request).await
    }

    pub async fn shutdown(&mut self) -> Result<(), String> {
        let client = self.client.shutdown().await;
        let server = self.server.database.shutdown().await;
        client.and(server)
    }
}
