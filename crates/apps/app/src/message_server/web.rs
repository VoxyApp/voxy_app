//! Browser persistence. L2 and L3 never share a database or an in-memory fallback.
//! Scope is intentionally demo-only: tenant/account are both [1; 16], not auth.
use super::generator::{SimpleRng, mock_message};
use super::{
    Before, ConversationId, LATEST_SEQUENCE, MessageDto, PAGE_SIZE, PAYLOAD_VERSION, Page,
};
use lib_protocol::identifiers::{IdUuid, MessageId};
use serde::{Deserialize, Serialize};

use js_sys::Promise;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/src/message_server/indexed_db.js")]
extern "C" {
    #[wasm_bindgen(catch, js_name = startupOptions)]
    fn startup_options() -> Result<String, JsValue>;
    #[wasm_bindgen(catch, js_name = openDatabase)]
    fn open_database(name: &str, reset: bool) -> Result<Promise, JsValue>;
    #[wasm_bindgen(catch, js_name = readRange)]
    fn read_range(db: &JsValue, scope: &str, start: i32, end: i32) -> Result<Promise, JsValue>;
    #[wasm_bindgen(catch, js_name = writeRange)]
    fn write_range(
        db: &JsValue,
        scope: &str,
        rows: &str,
        insert_only: bool,
    ) -> Result<Promise, JsValue>;
    #[wasm_bindgen(catch)]
    fn delay(milliseconds: u32) -> Result<Promise, JsValue>;
    #[wasm_bindgen(js_name = closeDatabase)]
    fn close_database(db: &JsValue);
}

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
        serde_json::from_str(&startup_options().map_err(js_error)?).map_err(|e| e.to_string())
    }
}

#[derive(Debug)]
struct Database(JsValue);

impl Drop for Database {
    fn drop(&mut self) {
        close_database(&self.0);
    }
}

#[derive(Serialize, Deserialize)]
struct Row {
    sequence: i64,
    id: MessageId,
    revision: i64,
    version: u16,
    tombstone: u8,
    payload: String,
}

impl Database {
    async fn open(namespace: &str, role: &str, reset: bool) -> Result<Self, String> {
        if namespace.is_empty() || namespace.len() > 1024 {
            return Err("invalid IndexedDB namespace".into());
        }
        let name = format!("voxy.messages.v1:{namespace}:{role}");
        open_database(&name, reset)
            .map_err(js_error)?
            .await
            .map(Self)
            .map_err(js_error)
    }

    async fn read(&self, request: Before) -> Result<Vec<MessageDto>, String> {
        let (start, end) = bounds(request)?;
        let value = read_range(
            &self.0,
            &scope(request.conversation),
            start as i32,
            end as i32,
        )
        .map_err(js_error)?
        .await
        .map_err(js_error)?;
        let json = value
            .as_string()
            .ok_or("IndexedDB returned non-string rows")?;
        let rows: Vec<Row> = serde_json::from_str(&json).map_err(|e| e.to_string())?;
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
            let dto: MessageDto = serde_json::from_str(&row.payload).map_err(|e| e.to_string())?;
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
                let payload = serde_json::to_string(message).map_err(|e| e.to_string())?;
                bytes += payload.len();
                if payload.len() > MAX_PAYLOAD_BYTES
                    || bytes > MAX_PAGE_BYTES
                    || !(1..=LATEST_SEQUENCE).contains(&message.sequence)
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
        let json = serde_json::to_string(&rows).map_err(|e| e.to_string())?;
        write_range(&self.0, &scope(conversation), &json, insert_only)
            .map_err(js_error)?
            .await
            .map_err(js_error)?;
        Ok(())
    }
}

fn scope(conversation: ConversationId) -> String {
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
    if !(1..=LATEST_SEQUENCE + 1).contains(&end) {
        return Err("cursor outside fake server history".into());
    }
    Ok(((end - i64::from(PAGE_SIZE)).max(1), end))
}

fn complete(request: Before, messages: &[MessageDto]) -> Result<bool, String> {
    let (start, end) = bounds(request)?;
    Ok(messages.len() == (end - start) as usize
        && messages
            .iter()
            .enumerate()
            .all(|(i, m)| m.sequence == start + i as i64))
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

    /// Inherent local future until the parent provides a non-Send wasm trait.
    pub async fn before(&mut self, request: Before) -> Result<Page, String> {
        let (start, end) = bounds(request)?;
        delay(75).map_err(js_error)?.await.map_err(js_error)?;
        let existing = self.database.read(request).await?;
        let mut rng = SimpleRng::new();
        let mut generated = Vec::new();
        for sequence in start..end {
            if existing.iter().any(|m| m.sequence == sequence) {
                continue;
            }
            generated.push(MessageDto {
                version: PAYLOAD_VERSION,
                sequence,
                revision: 1,
                message: mock_message(
                    &mut rng,
                    MessageId::new_v4(),
                    matches!(request.conversation, ConversationId::Channel { .. }),
                ),
            });
        }
        if !generated.is_empty() {
            self.database
                .write(request.conversation, &generated, true)
                .await?;
        }
        // Re-read committed winners: another tab may have inserted the same range.
        let messages = self.database.read(request).await?;
        if !complete(request, &messages)? {
            return Err("incomplete committed server range".into());
        }
        Ok(Page {
            messages,
            has_older: start > 1,
        })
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

    pub async fn before(&mut self, request: Before) -> Result<Page, String> {
        let (start, _) = bounds(request)?;
        let messages = self.client.read(request).await?;
        if complete(request, &messages)? {
            return Ok(Page {
                messages,
                has_older: start > 1,
            });
        }
        let page = self.server.before(request).await?;
        self.client
            .write(request.conversation, &page.messages, false)
            .await?;
        Ok(page)
    }
}
