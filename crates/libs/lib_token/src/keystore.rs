use crate::payload::Payload;
use crate::{token::Token, Error, Result};
use bytes::Bytes;
use ed25519_dalek::{SigningKey, VerifyingKey};
use lib_protocol::identifiers::KeyId;
use lib_utils::file;
use std::collections::HashMap;
use tracing::{debug, info, instrument, warn};

use crate::{payload::PayloadTrait, TokenBuilder};

#[derive(Debug, Clone)]
pub enum KeyFormat {
    /// 32 bytes of raw key
    PrivateRaw,
    /// 32 bytes of raw key
    PublicRaw,
    /// Der encoded private key (48 bytes)
    PrivateDer,
    /// Der encoded public key (44 bytes)
    PublicDer,
}

#[derive(Debug, Clone)]
pub struct KeyKind {
    pub path: &'static str,
    pub format: KeyFormat,
}

#[derive(Debug, Clone, Default)]
pub struct KeyFile {
    pub private_key: Option<KeyKind>,
    pub public_key: Option<KeyKind>,
}

impl KeyFile {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_private_der(mut self, path: &'static str) -> Self {
        debug!(path, "Adding private DER key");
        self.private_key = Some(KeyKind {
            path,
            format: KeyFormat::PrivateDer,
        });
        self
    }

    pub fn with_public_der(mut self, path: &'static str) -> Self {
        debug!(path, "Adding public DER key");
        self.public_key = Some(KeyKind {
            path,
            format: KeyFormat::PublicDer,
        });
        self
    }

    pub fn with_private_raw(mut self, path: &'static str) -> Self {
        debug!(path, "Adding private RAW key");
        self.private_key = Some(KeyKind {
            path,
            format: KeyFormat::PrivateRaw,
        });
        self
    }

    pub fn with_public_raw(mut self, path: &'static str) -> Self {
        debug!(path, "Adding public RAW key");
        self.public_key = Some(KeyKind {
            path,
            format: KeyFormat::PublicRaw,
        });
        self
    }
}

#[derive(Debug, Clone)]
pub struct KeyStoreConfig {
    pub keys: Vec<(KeyId, KeyFile)>,
}

#[derive(Debug)]
pub struct KeyStore {
    signing_keys: HashMap<KeyId, SigningKey>,
    verifying_keys: HashMap<KeyId, VerifyingKey>,
}

impl KeyStore {
    pub fn new() -> Self {
        debug!("Creating new empty KeyStore");
        Self {
            signing_keys: HashMap::new(),
            verifying_keys: HashMap::new(),
        }
    }

    /// Загружает ключи согласно конфигурации
    #[instrument(skip(config))]
    pub async fn from_config(config: KeyStoreConfig) -> Result<Self> {
        debug!(key_count = config.keys.len(), "Loading keys from config");
        let mut keystore = Self::new();

        for (key_id, key_file) in config.keys {
            debug!(?key_id, "Processing key file");

            let private_raw = if let Some(private) = key_file.private_key {
                debug!(?key_id, format = ?private.format, "Loading private key");
                Some(load_key_exact(&private).await?)
            } else {
                debug!(?key_id, "No private key provided");
                None
            };

            let public_raw = match &key_file.public_key {
                Some(public) => {
                    debug!(?key_id, format = ?public.format, "Loading public key");
                    Some(load_key_exact(public).await?)
                }
                None => {
                    warn!(?key_id, "No public key provided, skipping");
                    continue;
                }
            };

            if let (Some(private), Some(public)) = (private_raw, public_raw) {
                debug!(?key_id, "Adding signing key pair");
                keystore.add_signing_key(key_id, &private, &public);
            } else if let Some(public) = public_raw {
                debug!(?key_id, "Adding verifying key only");
                keystore.add_verifying_key(key_id, &public);
            }
        }

        info!(
            signing_keys = keystore.signing_keys.len(),
            verifying_keys = keystore.verifying_keys.len(),
            "KeyStore initialized successfully"
        );

        Ok(keystore)
    }

    pub fn add_signing_key(
        &mut self,
        key_id: KeyId,
        private_key: &[u8; 32],
        public_key: &[u8; 32],
    ) {
        debug!(?key_id, "Adding signing key pair");
        self.signing_keys
            .insert(key_id, SigningKey::from_bytes(private_key));
        self.verifying_keys
            .insert(key_id, VerifyingKey::from_bytes(public_key).unwrap());
    }

    pub fn add_verifying_key(&mut self, key_id: KeyId, public_key: &[u8; 32]) {
        debug!(?key_id, "Adding verifying key");
        self.verifying_keys
            .insert(key_id, VerifyingKey::from_bytes(public_key).unwrap());
    }

    #[instrument(skip(self, payload))]
    pub fn sign_token<T: PayloadTrait>(&self, key_id: KeyId, payload: T) -> Result<Token> {
        debug!(?key_id, "Signing token");
        let signing_key = self.signing_keys.get(&key_id).ok_or_else(|| {
            warn!(?key_id, "Signing key not found");
            Error::KeyNotFound
        })?;

        TokenBuilder::new(payload)
            .with_key_id(key_id)
            .sign_with(signing_key.clone())
            .build()
    }

    #[instrument(skip(self, token_bytes))]
    pub fn verify_token_bytes(&self, token_bytes: Bytes) -> Result<(Token, Payload)> {
        let token = Token::from_bytes(token_bytes)?;

        let payload = self.verify_token(&token)?;

        Ok((token, payload))
    }

    #[instrument(skip(self, token))]
    pub fn verify_token(&self, token: &Token) -> Result<Payload> {
        let key_id = token.key_id();
        debug!(?key_id, "Verifying token");

        let verifying_key = self.verifying_keys.get(&key_id).ok_or_else(|| {
            warn!(?key_id, "Verifying key not found");
            Error::KeyNotFound
        })?;

        let payload = token.verify_parse(&verifying_key.to_bytes())?;

        debug!(?key_id, token_type = ?payload.payload_type(), "Token verified successfully");
        Ok(payload)
    }

    /// Извлекает raw публичный ключ из DER
    #[instrument]
    pub fn extract_public_key(der: &[u8; 44]) -> Result<[u8; 32]> {
        debug!("Extracting public key from DER");
        let mut raw = [0u8; 32];
        raw.copy_from_slice(&der[12..44]);
        Ok(raw)
    }

    /// Извлекает raw приватный ключ из DER
    #[instrument]
    pub fn extract_private_key(der: &[u8; 48]) -> Result<[u8; 32]> {
        debug!("Extracting private key from DER");
        let mut raw = [0u8; 32];
        raw.copy_from_slice(&der[16..48]);
        Ok(raw)
    }
}

/// Загружает ключ с точным размером согласно формату
#[instrument(skip(kind))]
async fn load_key_exact(kind: &KeyKind) -> Result<[u8; 32]> {
    debug!(path = kind.path, format = ?kind.format, "Loading key file");

    match kind.format {
        KeyFormat::PublicRaw | KeyFormat::PrivateRaw => {
            debug!("Reading RAW key (32 bytes)");
            let bytes: [u8; 32] = file::read_bytes_exact(kind.path).await?;
            Ok(bytes)
        }
        KeyFormat::PrivateDer => {
            debug!("Reading private DER key (48 bytes)");
            let der: [u8; 48] = file::read_bytes_exact(kind.path).await?;
            KeyStore::extract_private_key(&der)
        }
        KeyFormat::PublicDer => {
            debug!("Reading public DER key (44 bytes)");
            let der: [u8; 44] = file::read_bytes_exact(kind.path).await?;
            KeyStore::extract_public_key(&der)
        }
    }
}
