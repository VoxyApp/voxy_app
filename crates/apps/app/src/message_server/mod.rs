//! Portable message protocol. Only `native` knows about SQLite/cache workers.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod cache;
pub mod domain;
pub mod generator;
pub mod ingress;
#[cfg(not(target_arch = "wasm32"))]
pub mod native;
pub(crate) mod storage;
#[cfg(target_arch = "wasm32")]
pub mod web;

use lib_utils::runtime::MaybeSend;
use lib_protocol::identifiers::MessageId;
use serde::{Deserialize, Serialize};

pub const PAGE_SIZE: u16 = 60;
pub const PAYLOAD_VERSION: u16 = 1;
pub const LATEST_SEQUENCE: i64 = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ConversationId {
    Chat(u64),
    Channel { server_id: u64, channel_id: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cursor {
    pub sequence: i64,
    pub id: MessageId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageDto {
    #[serde(default)]
    pub nonce: Option<MessageId>,
    pub version: u16,
    pub sequence: i64,
    pub revision: i64,
    pub message: domain::ChatMessageItem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Before {
    pub conversation: ConversationId,
    pub cursor: Option<Cursor>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Page {
    pub messages: Vec<MessageDto>,
    pub has_older: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendMessage {
    pub conversation: ConversationId,
    pub nonce: MessageId,
    pub message: domain::ChatMessageItem,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendAck {
    pub conversation: ConversationId,
    pub nonce: MessageId,
    pub message: MessageDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingMessage {
    pub request: SendMessage,
    pub error: Option<String>,
}

/// Implementations must return an ascending page and persist generated history
/// before replying. No storage implementation or UI state crosses this boundary.
pub trait MessageServer: MaybeSend + 'static {
    fn send(
        &mut self,
        _request: SendMessage,
    ) -> impl std::future::Future<Output = Result<SendAck, String>> + MaybeSend {
        async { Err("sending is not supported by this server".into()) }
    }

    fn shutdown(&mut self) -> impl std::future::Future<Output = Result<(), String>> + MaybeSend {
        async { Ok(()) }
    }

    fn before(
        &mut self,
        request: Before,
    ) -> impl std::future::Future<Output = Result<Page, String>> + MaybeSend;
}
