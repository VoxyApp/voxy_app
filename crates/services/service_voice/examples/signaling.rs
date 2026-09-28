#![allow(unused)]

use lib_quic::{
    Ssrc,
    datagram::{Datagram, DatagramType},
    server::QuicServer,
    tls::TlsLoader,
};
use service_media::Result;
use std::{env, path::Path};
use tracing::{debug, error, info};

#[tokio::main]
async fn main() -> Result<()> {
    let address = env::var("ADDRESS").unwrap_or("127.0.0.1:54321".to_string());

    Ok(())
}
