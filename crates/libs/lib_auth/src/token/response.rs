use crate::{Nonce, TokenType};
use lib_protocol::identifiers::SessionId;
use lib_protocol::PermMask;
use serde::{Deserialize, Serialize};

///Returned as answer for client request to get tokens
#[derive(Serialize, Deserialize, Debug, Default)]
pub struct TokenResponse {
    pub token_type: TokenType,
    pub access_token: String,
    pub refresh_token: String,
    pub session_id: SessionId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nonce: Option<Nonce>,
    pub perms: PermMask,
    pub expires_in: u64,
}
