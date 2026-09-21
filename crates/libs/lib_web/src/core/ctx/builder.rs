use super::Ctx;
use super::Result;
use lib_auth::token::Attributes;
use lib_protocol::identifiers::ClientId;
use lib_protocol::identifiers::SessionId;
use lib_protocol::identifiers::UserId;
use lib_protocol::PermMask;

#[derive(Default)]
pub struct CtxBuilder {
    user_id: Option<UserId>,
    client_id: Option<ClientId>,
    session_id: Option<SessionId>,
    perms: PermMask,
    attributes: Option<Attributes>,
    state: Option<u128>,
}

impl CtxBuilder {
    pub const fn user_id(mut self, user_id: UserId) -> Self {
        self.user_id = Some(user_id);
        self
    }

    pub const fn client_id(mut self, client_id: ClientId) -> Self {
        self.client_id = Some(client_id);
        self
    }

    pub const fn state(mut self, state: Option<u128>) -> Self {
        self.state = state;
        self
    }

    pub const fn session_id(mut self, session_id: SessionId) -> Self {
        self.session_id = Some(session_id);
        self
    }

    pub const fn attributes(mut self, attributes: Attributes) -> Self {
        self.attributes = Some(attributes);
        self
    }

    pub const fn perms(mut self, perms: PermMask) -> Self {
        self.perms = perms;
        self
    }

    pub fn build(self) -> Result<Ctx> {
        let Some(client_id) = self.client_id else {
            return Err(super::Error::CtxNoClientId);
        };

        let Some(session_id) = self.session_id else {
            return Err(super::Error::CtxNoSessionId);
        };

        let Some(attributes) = self.attributes else {
            return Err(super::Error::CtxNoAttributes);
        };

        Ctx::new(self.user_id, client_id, session_id, attributes, self.perms)
    }
}
