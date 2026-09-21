use std::time::Duration;

use lib_protocol::handler::Handler;

async fn client() {
    // get access_token + refresh_token
    // connect to gateway
    // do something with messages
}

async fn gateway() {}

async fn message_service() {}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let gateway_handle = tokio::spawn(gateway());
    let messages_handle = tokio::spawn(message_service());

    tokio::time::sleep(Duration::from_millis(300)).await;

    client().await;

    Ok(())
}

pub struct MessageService {}

impl Handler for MessageService {
    type Error;

    type Message = ();

    async fn handle(&mut self, message: Self::Message) -> Result<bool, Self::Error> {
        todo!()
    }

    async fn receive(&mut self) -> Result<Option<Self::Message>, Self::Error> {
        todo!()
    }
}

pub struct Gateway {}

impl Handler for Gateway {
    type Error;

    type Message;

    async fn handle(&mut self, message: Self::Message) -> Result<bool, Self::Error> {
        todo!()
    }

    async fn receive(&mut self) -> Result<Option<Self::Message>, Self::Error> {
        todo!()
    }
}
