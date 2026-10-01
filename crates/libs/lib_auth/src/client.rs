use crate::protocol::identifiers::ClientId;
use crate::token::TokenResponse;
use crate::utils::UriBuilder;
use crate::{ClientSecret, CodeChallengeMethod, CodeVerifier, Prompt, ResponseType, State};
use crate::{Error, Result};
use grapple_utils::b64u;
use lib_crypto::random::TryRandom;
use lib_protocol::{Lang, PermMask};
use reqwest::Client as HttpClient;
use serde_json::Value;
use std::collections::HashMap;

pub fn parse_query_to_hashmap(url: &str) -> HashMap<String, String> {
    let (_, query) = url.split_once('?').unwrap_or(("", ""));
    form_urlencoded::parse(query.as_bytes())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

pub struct AuthClient {
    http: HttpClient,
    base_url: String,
    client_id: ClientId,
    client_secret: Option<ClientSecret>,
    redirect_uri: String,
    lang: Lang,
}

pub struct AuthorizeUrl {
    pub url: String,
    pub state: State,
    pub verifier: CodeVerifier,
}

impl AuthClient {
    pub fn new(config: AuthConfig) -> Self {
        Self {
            http: HttpClient::new(),
            base_url: config.base_url,
            client_id: config.client_id,
            client_secret: config.client_secret,
            redirect_uri: config.redirect_uri,
            lang: config.lang,
        }
    }

    pub fn authorize_url(&self, perms: Option<PermMask>, prompt: Prompt) -> Result<AuthorizeUrl> {
        let state = State::try_rand()?;
        let verifier = CodeVerifier::try_rand()?;
        let challenge = verifier.to_challenge();

        let client_id = self.client_id.to_string();
        let state_b64 = b64u::encode(state.as_bytes());
        let challenge_b64 = b64u::encode(challenge.as_bytes());
        let perms_hex = perms.map(|v| v.to_hex());

        let url = UriBuilder::new(&self.base_url)
            .with_path("/authorize")
            .with_response_type_str(ResponseType::Code.as_str())
            .with_client_id_str(&client_id)
            .with_redirect_uri_str(&self.redirect_uri)
            .with_state_str(&state_b64)
            .with_code_challenge_str(&challenge_b64)
            .with_code_challenge_method_str(CodeChallengeMethod::S256.as_str())
            .with_param_str_opt("perms", perms_hex)
            .with_prompt_str(prompt.as_str())
            .with_param_str("lang", self.lang.as_str())
            .build(true);

        Ok(AuthorizeUrl {
            url,
            state,
            verifier,
        })
    }

    pub async fn exchange_code(
        &self,
        code: String,
        verifier: CodeVerifier,
    ) -> Result<TokenResponse> {
        let client_id = self.client_id.to_string();
        let verifier = verifier.to_base64();
        let client_secret = self.client_secret.clone().map(|v| v.to_base64());

        let mut params = HashMap::new();
        params.insert("grant_type", "authorization_code");
        params.insert("client_id", &client_id);
        params.insert("code", &code);
        params.insert("code_verifier", &verifier);

        if let Some(secret) = &client_secret {
            params.insert("client_secret", &secret);
        }

        let resp = self
            .http
            .post(format!("{}/token", self.base_url))
            .form(&params)
            .send()
            .await?;

        if !resp.status().is_success() {
            let error: Value = resp.json().await?;
            return Err(Error::TokenExchange(format!(
                "Token exchange failed: {}",
                error
            )));
        }

        let token: TokenResponse = resp.json().await?;
        Ok(token)
    }

    pub async fn refresh_token(&self, refresh_token: &str) -> Result<TokenResponse> {
        let client_id = self.client_id.to_string();
        let client_secret = self.client_secret.clone().map(|v| v.to_base64());

        let mut params = HashMap::new();
        params.insert("grant_type", "refresh_token");
        params.insert("client_id", &client_id);
        params.insert("refresh_token", &refresh_token);

        if let Some(secret) = &client_secret {
            params.insert("client_secret", &secret);
        }

        let resp = self
            .http
            .post(format!("{}/token", self.base_url))
            .form(&params)
            .send()
            .await?;

        if !resp.status().is_success() {
            let error: Value = resp.json().await?;
            return Err(Error::Refresh(format!("Refresh failed: {}", error)));
        }

        let token: TokenResponse = resp.json().await?;
        Ok(token)
    }
}

#[derive(Debug)]
pub struct AuthConfig {
    pub base_url: String,
    pub client_id: ClientId,
    pub client_secret: Option<ClientSecret>,
    pub redirect_uri: String,
    pub lang: Lang,
}
