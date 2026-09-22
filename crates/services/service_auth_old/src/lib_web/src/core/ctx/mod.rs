// region:    --- Modules

mod builder;
mod error;

use lib_auth::token::Attributes;
use lib_protocol::{
    identifiers::{ClientId, IdUuid, SessionId, TenantId, UserId},
    uuid::Uuid,
    Flags, PermMask, Region, TrustLevel,
};

pub use self::error::{Error, Result};
pub use builder::CtxBuilder;

// endregion: --- Modules

#[derive(Clone, Debug)]
pub struct Ctx {
    user_id: Option<UserId>,
    client_id: ClientId,
    session_id: SessionId,
    attributes: Attributes,
    perms: PermMask,
}

// Constructors
#[allow(unused)]
impl Ctx {
    const ROOT_ID: Uuid = Uuid::from_u128(0);

    pub fn builder() -> CtxBuilder {
        CtxBuilder::default()
    }

    pub fn new(
        user_id: Option<UserId>,
        client_id: ClientId,
        session_id: SessionId,
        attributes: Attributes,
        perms: PermMask,
    ) -> Result<Self> {
        if user_id == Some(UserId::from_uuid(Self::ROOT_ID)) {
            return Err(Error::CtxCannotNewRootCtx);
        }

        Ok(Self {
            user_id,
            session_id,
            client_id,
            attributes,
            perms,
        })
    }
}

// Getters
impl Ctx {
    pub const fn user_id(&self) -> Option<UserId> {
        self.user_id
    }

    pub const fn perms(&self) -> PermMask {
        self.perms
    }

    pub const fn session_id(&self) -> SessionId {
        self.session_id
    }

    pub const fn client_id(&self) -> ClientId {
        self.client_id
    }

    pub const fn attributes(&self) -> Attributes {
        self.attributes
    }

    pub const fn tenant_id(&self) -> TenantId {
        self.attributes.tenant_id
    }

    pub const fn region(&self) -> Region {
        self.attributes.region
    }

    pub fn trust_level(&self) -> TrustLevel {
        self.attributes.trust_level
    }

    pub const fn flags(&self) -> Flags {
        self.attributes.flags
    }

    pub fn is_superuser(&self) -> bool {
        self.attributes.is_superuser()
    }

    pub fn is_tenant_admin(&self) -> bool {
        self.attributes.is_tenant_admin()
    }

    pub const fn has_flag(&self, flag: Flags) -> bool {
        self.attributes.has_flag(flag)
    }

    pub fn can_access_tenant_data(&self, target: TenantId) -> bool {
        self.attributes.can_access_tenant_data(target)
    }
}
