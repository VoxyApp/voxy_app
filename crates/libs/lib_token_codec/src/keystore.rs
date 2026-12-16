use crate::payload::Payload;
use crate::{Error, Result, token::Token};
use bytes::Bytes;
use ed25519_dalek::{SigningKey, VerifyingKey};
use lib_protocol::identifiers::KeyId;
use std::collections::HashMap;
use std::path::PathBuf;
use tracing::{debug, info, instrument, warn};

use crate::{TokenBuilder, payload::PayloadTrait};

#[derive(Debug, Clone)]
pub enum KeyFormat {
    /// 32 bytes of raw key
    #[cfg(feature = "file")]
    PrivateRaw,
    /// 32 bytes of raw key
    #[cfg(feature = "file")]
    PublicRaw,
    /// Der encoded private key (48 bytes)
    #[cfg(feature = "file")]
    PrivateDer,
    /// Der encoded public key (44 bytes)
    #[cfg(feature = "file")]
    PublicDer,
    /// 32 bytes of raw key
    PrivateRawLoaded([u8; 32]),
    /// 32 bytes of raw key
    PublicRawLoaded([u8; 32]),
}

#[derive(Debug, Clone)]
pub struct KeyKind {
    pub path: Option<PathBuf>,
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

    pub fn with_private_loaded(mut self, bytes: [u8; 32]) -> Self {
        self.private_key = Some(KeyKind {
            path: None,
            format: KeyFormat::PrivateRawLoaded(bytes),
        });
        self
    }

    pub fn with_public_loaded(mut self, bytes: [u8; 32]) -> Self {
        self.public_key = Some(KeyKind {
            path: None,
            format: KeyFormat::PublicRawLoaded(bytes),
        });
        self
    }
}

#[cfg(feature = "file")]
impl KeyFile {
    pub fn with_private_der(mut self, name: impl Into<PathBuf>) -> Self {
        let name = name.into();

        debug!("Adding private DER key {:?}", name.to_str());
        self.private_key = Some(KeyKind {
            path: Some(name),
            format: KeyFormat::PrivateDer,
        });
        self
    }

    pub fn with_public_der(mut self, name: impl Into<PathBuf>) -> Self {
        let name = name.into();

        debug!("Adding public DER key {:?}", name.to_str());
        self.public_key = Some(KeyKind {
            path: Some(name),
            format: KeyFormat::PublicDer,
        });
        self
    }

    pub fn with_private_raw(mut self, name: impl Into<PathBuf>) -> Self {
        let name = name.into();

        debug!("Adding private RAW key {:?}", name.to_str());
        self.private_key = Some(KeyKind {
            path: Some(name),
            format: KeyFormat::PrivateRaw,
        });
        self
    }

    pub fn with_public_raw(mut self, name: impl Into<PathBuf>) -> Self {
        let name = name.into();

        debug!("Adding public RAW key {:?}", name.to_str());
        self.public_key = Some(KeyKind {
            path: Some(name),
            format: KeyFormat::PublicRaw,
        });
        self
    }
}

#[derive(Debug, Clone)]
pub struct KeyStoreConfig {
    pub keys: Vec<(KeyId, KeyFile)>,
    pub keys_dir: PathBuf,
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
                Some(load_key_exact(&config.keys_dir, &private).await?)
            } else {
                debug!(?key_id, "No private key provided");
                None
            };

            let public_raw = match &key_file.public_key {
                Some(public) => {
                    debug!(?key_id, format = ?public.format, "Loading public key");
                    Some(load_key_exact(&config.keys_dir, public).await?)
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

#[cfg(feature = "file")]
fn path_from_kind(dir: &PathBuf, kind: &KeyKind) -> Result<PathBuf> {
    let Some(path) = &kind.path else {
        return Err(Error::KeyPathNotSet);
    };

    Ok(dir.join(path))
}

/// Загружает ключ с точным размером согласно формату
#[instrument(skip(kind))]
async fn load_key_exact(dir: &PathBuf, kind: &KeyKind) -> Result<[u8; 32]> {
    #[cfg(feature = "file")]
    use lib_utils::file;

    match kind.format {
        KeyFormat::PrivateRawLoaded(bytes) | KeyFormat::PublicRawLoaded(bytes) => {
            debug!("Setting RAW loaded key (32 bytes)");
            Ok(bytes)
        }

        #[cfg(feature = "file")]
        KeyFormat::PublicRaw | KeyFormat::PrivateRaw => {
            let path = path_from_kind(dir, kind)?;

            debug!("Reading RAW key (32 bytes)");
            let bytes: [u8; 32] = file::read_bytes_exact(path).await?;
            Ok(bytes)
        }
        #[cfg(feature = "file")]
        KeyFormat::PrivateDer => {
            let path = path_from_kind(dir, kind)?;

            debug!("Reading private DER key (48 bytes)");
            let der: [u8; 48] = file::read_bytes_exact(path).await?;
            KeyStore::extract_private_key(&der)
        }
        #[cfg(feature = "file")]
        KeyFormat::PublicDer => {
            let path = path_from_kind(dir, kind)?;

            debug!("Reading public DER key (44 bytes)");
            let der: [u8; 44] = file::read_bytes_exact(path).await?;
            KeyStore::extract_public_key(&der)
        }
    }
}
