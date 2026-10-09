use lib_common::runtime::tokio;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

#[tokio::main]
pub async fn main() -> service_messages::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter("info,lib_quic=debug")
        .init();

    Ok(())
}
