#![feature(split_array)]

pub mod datagram;
pub mod stream;

#[cfg(feature = "quic")]
pub mod quic; // client, server, tls, datagram

// #[cfg(feature = "ws")]
// pub mod ws; // client, session, stream

#[cfg(not(target_arch = "wasm32"))]
pub mod tls;

mod error;
mod runtime;
mod traits;

pub use error::{Error, Result};
pub use stream::Stream;

pub use traits::{DatagramTransport, StreamRecv, StreamSend, StreamTransport};
