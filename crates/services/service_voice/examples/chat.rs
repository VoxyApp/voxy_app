use lib_common::runtime::tokio;
use lib_utils::time::Duration;

async fn client() {
    // get access_token + refresh_token
    // connect to gateway
    // do something with messages
}

async fn gateway() {}

async fn message_service() {}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _gateway_handle = tokio::spawn(gateway());
    let _messages_handle = tokio::spawn(message_service());

    tokio::time::sleep(Duration::from_millis(300)).await;

    client().await;

    Ok(())
}
