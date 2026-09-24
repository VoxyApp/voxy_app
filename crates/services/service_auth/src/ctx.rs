use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{ClientId, RequestId, SessionId, TenantId, UserId},
};
use lib_token::payload::AccessPayload;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Ctx {
    pub user_id: Option<UserId>,
    pub client_id: ClientId,
    pub session_id: SessionId,
    pub tenant_id: TenantId,
    pub perms: PermMask,
    pub region: Region,
    pub trust_level: TrustLevel,
    pub flags: Flags,
    pub request_id: RequestId,
}

impl Ctx {
    pub fn from_access_payload(payload: &AccessPayload, request_id: RequestId) -> Self {
        Self {
            user_id: payload.user_id,
            client_id: payload.client_id,
            session_id: payload.session_id,
            tenant_id: payload.attributes.tenant_id,
            perms: payload.perm_mask,
            region: payload.attributes.region,
            trust_level: payload.attributes.trust_level,
            flags: payload.attributes.flags,
            request_id,
        }
    }
}

#[derive(Debug, Clone, Copy, thiserror::Error, strum_macros::AsRefStr)]
pub enum CtxError {
    #[error("no token provided")]
    NoToken,

    #[error("invalid token")]
    InvalidToken,

    #[error("token expired")]
    Expired,

    #[error("tenant not found")]
    TenantNotFound,
}
