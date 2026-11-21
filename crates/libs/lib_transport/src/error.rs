use thiserror::Error;

#[cfg(all(feature = "quic", not(target_arch = "wasm32")))]
use webtrans::quinn::{ClientError as QuinnClientError, ServerError as QuinnServerError};

use lib_protocol::{Slot, identifiers::StreamIdError};

use crate::stream::Kind;

#[derive(Error, Debug)]
pub enum Error {
    // ─── Протокол ───────────────────────────────────────────────
    #[error("Envelope Header Parse error: {0}")]
    EnvelopeHeaderParse(#[from] lib_protocol::envelope::EnvelopeHeaderError),

    #[error("Codec error: {0}")]
    CodecError(#[from] lib_protocol::codec::CodecError),

    #[error("Protocol error: {0}")]
    ProtocolError(#[from] lib_protocol::Error),

    #[error("Protocol error: {0}")]
    Protocol(String),

    #[error("Stream id error: {0}")]
    StreamId(#[from] StreamIdError),

    #[error("Unexpected stream kind on wire: expected {expected}, got {got}")]
    UnexpectedStreamKind { expected: Kind, got: Kind },

    // ─── Ввод / сеть ────────────────────────────────────────────
    #[error("Addr parse error: {0}")]
    AddrParse(#[from] std::net::AddrParseError),

    #[error("Url error: {0}")]
    UrlParse(#[from] url::ParseError),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    // ─── WebTransport: высокоуровневые ──────────────────────────
    #[error("Server error: {0}")]
    #[cfg(all(feature = "quic", not(target_arch = "wasm32")))]
    QuicServerError(#[from] QuinnServerError),

    #[error("Client error: {0}")]
    #[cfg(all(feature = "quic", not(target_arch = "wasm32")))]
    QuicClientError(#[from] QuinnClientError),

    // ─── Соединение (обёртки над Quinn) ─────────────────────────
    #[error("Connection failed: {0}")]
    ConnectionFailed(String),

    #[error("Connection closed")]
    ConnectionClosed,

    #[error("Connection lost: {0}")]
    ConnectionLost(String),

    // ─── Стримы (обёртки над Quinn) ─────────────────────────────
    #[error("Stream read failed: {0}")]
    StreamReadFailed(String),

    #[error("Stream write failed: {0}")]
    StreamWriteFailed(String),

    #[error("Stream {0} not ready")]
    StreamNotReady(String),

    #[error("Stream closed")]
    StreamClosed,

    #[error("Stream creation failed")]
    StreamCreationFailed,

    #[error("No stream type received in opening of stream")]
    NoStreamTypeReceived,

    // ─── Датаграммы (обёртки над Quinn) ─────────────────────────
    #[error("Datagram send failed: {0}")]
    DatagramSendFailed(String),

    #[error("Datagram recv failed: {0}")]
    DatagramRecvFailed(String),

    #[error("Invalid datagram header")]
    InvalidDatagramHeader,

    #[error(
        "Datagram too large: size={size}, max payload={max}, header={header_size}, total max={total_max}"
    )]
    DatagramTooLarge {
        size: usize,
        max: usize,
        header_size: usize,
        total_max: usize,
    },

    // ─── TLS ────────────────────────────────────────────────────
    #[error("TLS error: {0}")]
    #[cfg(not(target_arch = "wasm32"))]
    Tls(#[from] rustls::Error),

    #[error("Crypto error: {0}")]
    Crypto(#[from] lib_crypto::Error),

    #[error("WASM error: {0}")]
    #[cfg(all(feature = "quic", target_arch = "wasm32"))]
    Wasm(#[from] webtrans::wasm::Error),

    #[error("Failed to create private key")]
    FailedToCreatePrivateKey,

    #[error("No valid private key found")]
    NoPrivateKey,

    #[error("No valid certificate found")]
    NoCertificate,

    #[error("Failed to parse certificate")]
    CertParseError,

    #[error("No initial cipher suite")]
    NoInitialCipherSuite,

    // ─── Сообщения ──────────────────────────────────────────────
    #[error("Message too large: {0} bytes, expected max {1}")]
    MessageTooLarge(usize, usize),

    #[error("Invalid buffer size: {0}")]
    InvalidBufferSize(String),

    #[error("Got empty message")]
    EmptyMessage,

    #[error("Incomplete message")]
    IncompleteMessage,

    #[error("EOF")]
    Eof,

    // ─── Аутентификация ─────────────────────────────────────────
    #[error("Invalid auth token")]
    InvalidToken,

    #[error("Invalid auth")]
    InvalidAuth,

    // ─── Слоты ──────────────────────────────────────────────────
    #[error("Slot {0} not found")]
    SlotNotFound(Slot),

    #[error("Slot {0} disabled")]
    SlotDisabled(Slot),

    // ─── Прочее ─────────────────────────────────────────────────
    #[error("Other error occured: {0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;
