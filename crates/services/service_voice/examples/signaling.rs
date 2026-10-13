#![allow(unused)]

use lib_common::runtime::tokio;
use lib_quic::{
    datagram::{Datagram, DatagramType},
    server::QuicServer,
    tls::TlsLoader,
};
use service_voice::Result;
use std::{env, path::Path};
use tracing::{debug, error, info};

#[tokio::main]
async fn main() -> Result<()> {
    let address = env::var("ADDRESS").unwrap_or("127.0.0.1:54321".to_string());

    Ok(())
}
