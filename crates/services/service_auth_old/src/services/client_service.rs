use std::sync::Arc;

// src/services/client_service.rs
use crate::models::auth::client_info::{ClientInfoAuthorize, ClientInfoToken};
use grapple_pwd::SchemeStatus;
use lib_web::{
    auth::{
        errors::{AuthorizeError, NotFoundError, TokenError},
        ClientSecret,
    },
    core::db::ScyllaClient,
    protocol::identifiers::{ClientId, TenantId},
    Error, Result,
};
use tracing::debug;

#[derive(Clone)]
pub struct ClientService {
    scylla: Arc<ScyllaClient>,
}

impl ClientService {
    pub fn new(scylla: Arc<ScyllaClient>) -> Self {
        Self { scylla }
    }

    /// Validate client for authorization
    pub async fn validate_for_authorize(
        &self,
        client_id: ClientId,
        tenant_id: TenantId,
        redirect_uri: &[u8],
    ) -> Result<ClientInfoAuthorize> {
        let client = self
            .scylla
            .get_optional(ClientInfoAuthorize::maybe_find_first_by_id_and_tenant_id(
                client_id, tenant_id,
            ))
            .await?
            .ok_or_else(|| Error::OAuth2(NotFoundError::Client.into()))?;

        if !client.is_active {
            return Err(Error::OAuth2(AuthorizeError::ClientIsDeactivated.into()));
        }

        if !client.redirection_uris.contains(redirect_uri) {
            return Err(Error::OAuth2(AuthorizeError::RedirectUriNotAllowed.into()));
        }

        Ok(client)
    }

    /// Validate client for token exchange
    pub async fn validate_for_token(
        &self,
        client_id: ClientId,
        tenant_id: TenantId,
        client_secret: Option<ClientSecret>,
    ) -> Result<ClientInfoToken> {
        let mut client = self
            .scylla
            .get_optional(ClientInfoToken::maybe_find_first_by_id_and_tenant_id(
                client_id, tenant_id,
            ))
            .await?
            .ok_or_else(|| Error::OAuth2(NotFoundError::Client.into()))?;

        if !client.is_active {
            return Err(Error::OAuth2(TokenError::ClientDeactivated.into()));
        }

        if let Some(secret) = client_secret {
            if !client.is_private {
                return Err(Error::OAuth2(TokenError::ClientNotPrivate.into()));
            }

            match client.validate_secret(&secret).await? {
                SchemeStatus::Ok => {}
                SchemeStatus::Outdated => {
                    client.update_secret(&secret).await?;
                    self.scylla.update(&client).await?;
                    debug!("Client {} updated secret", client.id);
                }
            }
        }

        Ok(client)
    }

    /// Check if client requires consent
    pub fn requires_consent(&self, client: &ClientInfoAuthorize) -> bool {
        client.require_consent
    }
}
