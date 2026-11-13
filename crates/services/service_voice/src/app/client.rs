use lib_protocol::bytes::Bytes;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct ClientHello {
    access_token: Bytes,
}

pub struct VoiceClient {}

impl VoiceClient {
    pub fn connect() {}
}
