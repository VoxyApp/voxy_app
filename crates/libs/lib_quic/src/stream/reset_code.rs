//! WebTransport application error codes for stream cancellation.
//!
//! Used with `SendStream::reset(code)` and `RecvStream::stop(code)`.
//! https://w3c.github.io/webtransport/#webtransport-codes
//!
//! Use these instead of magic numbers — the numeric values are part of
//! the wire contract and must match between peers.

pub const NO_ERROR: u32 = 0x00;
pub const INTERNAL_ERROR: u32 = 0x01;
pub const CONNECTION_REFUSED: u32 = 0x02;
pub const FLOW_CONTROL_ERROR: u32 = 0x03;
pub const STREAM_LIMIT_ERROR: u32 = 0x04;
pub const STREAM_STATE_ERROR: u32 = 0x05;
pub const FINAL_SIZE_ERROR: u32 = 0x06;
pub const FRAME_ENCODING_ERROR: u32 = 0x07;
pub const REQUEST_CANCELLED: u32 = 0x08;
pub const TRANSPORT_PARAMETER_ERROR: u32 = 0x09;
pub const CONNECTION_ID_LIMIT_ERROR: u32 = 0x0a;
pub const PROTOCOL_VIOLATION: u32 = 0x0b;
pub const INVALID_TOKEN: u32 = 0x0c;
pub const APPLICATION_ERROR: u32 = 0x0d;
pub const CRYPTO_BUFFER_EXCEEDED: u32 = 0x0e;
pub const KEY_UPDATE_ERROR: u32 = 0x0f;
pub const AEAD_LIMIT_REACHED: u32 = 0x10;
pub const NO_VIABLE_PATH: u32 = 0x11;
