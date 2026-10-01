use crate::{Error, Result, consts::key_id};
use lib_token::keystore::{KeyFile, KeyStore, KeyStoreConfig};
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

pub fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new("service_messages=debug,lib_token=debug,lib_protocol=debug,sqlx=warn")
    });

    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_target(true))
        .init();
}

pub async fn init_keystore(keys_dir: &'static str) -> Result<KeyStore> {
    let ks_config = KeyStoreConfig {
        keys_dir: keys_dir.into(),
        keys: vec![
            (
                key_id::ACCESS,
                KeyFile::new()
                    .with_private_raw("access_token.key")
                    .with_public_raw("access_token.pub"),
            ),
            (
                key_id::REFRESH,
                KeyFile::new()
                    .with_private_raw("refresh_token.key")
                    .with_public_raw("refresh_token.pub"),
            ),
            (
                key_id::ID,
                KeyFile::new()
                    .with_private_raw("id_token.key")
                    .with_public_raw("id_token.pub"),
            ),
            (
                key_id::TMP,
                KeyFile::new()
                    .with_private_raw("tmp_token.key")
                    .with_public_raw("tmp_token.pub"),
            ),
            (
                key_id::CSRF,
                KeyFile::new()
                    .with_private_raw("csrf_token.key")
                    .with_public_raw("csrf_token.pub"),
            ),
        ],
    };

    KeyStore::from_config(ks_config).await.map_err(Error::from)
}
