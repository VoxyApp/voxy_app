use quinn::rustls;
use thiserror::Error;

use lib_protocol::{Slot, StreamType};

#[derive(Error, Debug)]
pub enum Error {
    #[error("Envelope Header Parse error: {0}")]
    EnvelopeHeaderParse(#[from] lib_protocol::envelope::EnvelopeHeaderError),

    #[error("Codec error: {0}")]
    CodecError(#[from] lib_protocol::codec::CodecError),

    #[error("Protocol error: {0}")]
    ProtocolError(#[from] lib_protocol::Error),

    #[error("Addr parse error: {0}")]
    AddrParse(#[from] std::net::AddrParseError),

    #[error("Quinn Connect error: {0}")]
    QuinnConnect(#[from] quinn::ConnectError),

    #[error("Quinn error: {0}")]
    QuinnError(String),

    #[error("Quinn Read error: {0}")]
    QuinnRead(#[from] quinn::ReadError),

    #[error("Quinn ClosedStream error: {0}")]
    QuinnClosedStream(#[from] quinn::ClosedStream),

    #[error("Quinn ReadToEnd error: {0}")]
    QuinnReadToEnd(#[from] quinn::ReadToEndError),

    #[error("Quinn Write error: {0}")]
    QuinnWrite(#[from] quinn::WriteError),

    #[error("Quinn Send Datagram error: {0}")]
    QuinnSendDatagram(#[from] quinn::SendDatagramError),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("TLS error: {0}")]
    Tls(#[from] rustls::Error),

    #[error("Rcgen error: {0}")]
    RcGen(#[from] rcgen::Error),

    #[error("QUIC connection error: {0}")]
    Quic(#[from] quinn::ConnectionError),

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

    #[error("Protocol error: {0}")]
    Protocol(String),

    #[error("Message too large: {0} bytes, expected max {1}")]
    MessageTooLarge(usize, usize),
    #[error("Invalid buffer size: {0}")]
    InvalidBufferSize(String),
    #[error("Got empty message")]
    EmptyMessage,
    #[error("Connection not found")]
    ConnectionNotFound,
    #[error("Invalid auth token")]
    InvalidToken,
    #[error("Stream {0} not ready")]
    StreamNotReady(String),
    #[error("Stream сlosed")]
    StreamClosed,
    #[error("No stream type received in opening of stream")]
    NoStreamTypeReceived,
    #[error("Unexpected StreamType, expected: {0}, got {1}")]
    UnexpectedStreamType(StreamType, StreamType),
    #[error("Connection closed")]
    ConnectionClosed,
    #[error("Other error occured: {0}")]
    Other(String),

    #[error(
        "Datagram too large: size={size}, max payload={max}, header={header_size}, total max={total_max}"
    )]
    DatagramTooLarge {
        size: usize,
        max: usize,
        header_size: usize,
        total_max: usize,
    },
    #[error("Invalid auth")]
    InvalidAuth,
    #[error("Stream creation failed")]
    StreamCreationFailed,
    #[error("Incomplete message")]
    IncompleteMessage,
    #[error("EOF")]
    Eof,
    #[error("Invalid datagram header")]
    InvalidDatagramHeader,
    #[error("Slot {0} not found")]
    SlotNotFound(Slot),
    #[error("Slot {0} disabled")]
    SlotDisabled(Slot),
}

pub type Result<T> = std::result::Result<T, Error>;
