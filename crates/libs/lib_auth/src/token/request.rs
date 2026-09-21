use crate::{ClientSecret, CodeVerifier, GrantType};
use lib_protocol::identifiers::ClientId;
use serde::{Deserialize, Serialize};

/// Used for handling POST from clients to get tokens
#[derive(Deserialize, Serialize, Debug)]
pub struct TokenRequest {
    pub grant_type: GrantType,

    pub client_id: ClientId,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<ClientSecret>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_verifier: Option<CodeVerifier>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
}

#[cfg(feature = "validate")]
impl validator::Validate for TokenRequest {
    fn validate(&self) -> Result<(), validator::ValidationErrors> {
        let mut errors = validator::ValidationErrors::new();

        match self.grant_type {
            GrantType::AuthorizationCode => {
                // code обязателен
                if self.code.is_none() {
                    let mut err = validator::ValidationError::new("required");
                    err.message = Some("code is required for authorization_code".into());
                    errors.add("code", err);
                }

                // code_verifier обязателен (PKCE mandatory!)
                if self.code_verifier.is_none() {
                    let mut err = validator::ValidationError::new("required");
                    err.message = Some("code_verifier is required (PKCE mandatory)".into());
                    errors.add("code_verifier", err);
                }
            }

            GrantType::RefreshToken => {
                // refresh_token обязателен
                if self.refresh_token.is_none() {
                    let mut err = validator::ValidationError::new("required");
                    err.message = Some("refresh_token is required for refresh_token".into());
                    errors.add("refresh_token", err);
                }

                // refresh_token не должен быть пустым
                if let Some(token) = &self.refresh_token {
                    if token.trim().is_empty() {
                        let mut err = validator::ValidationError::new("empty");
                        err.message = Some("refresh_token cannot be empty".into());
                        errors.add("refresh_token", err);
                    }
                }
            }

            GrantType::ClientCredentials => {
                // client_secret обязателен для private clients
                if self.client_secret.is_none() {
                    let mut err = validator::ValidationError::new("required");
                    err.message = Some("client_secret is required for client_credentials".into());
                    errors.add("client_secret", err);
                }
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}
