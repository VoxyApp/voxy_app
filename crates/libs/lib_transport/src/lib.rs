#![feature(split_array)]

pub mod datagram;
pub mod stream;

#[cfg(feature = "quic")]
pub mod quic; // client, server, tls, datagram

// #[cfg(feature = "ws")]
// pub mod ws; // client, session, stream

#[cfg(not(target_arch = "wasm32"))]
#[cfg(all(
    not(target_arch = "wasm32"),
    any(feature = "rustls_aws", feature = "rustls_ring")
))]
pub mod tls;

#[cfg(all(
    not(target_arch = "wasm32"),
    not(any(feature = "rustls_aws", feature = "rustls_ring"))
))]
compile_error!("one of the features should be enabled: [`rustls_aws`, `rustls_ring`]");

mod error;
mod runtime;
mod traits;

pub use error::{Error, Result};
pub use stream::Stream;

pub use traits::{DatagramTransport, StreamRecv, StreamSend, StreamTransport};
