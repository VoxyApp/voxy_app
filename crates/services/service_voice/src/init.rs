// =============================================================
// KeyStore
// =============================================================

use crate::consts::key_id;
use crate::{Error, Result};
use lib_auth::token::keystore::{KeyFile, KeyStore, KeyStoreConfig};

pub async fn init_keystore(keys_dir: &'static str) -> Result<KeyStore> {
    let ks_config = KeyStoreConfig {
        keys_dir: keys_dir.into(),
        keys: vec![
            (
                key_id::ACCESS,
                KeyFile::new().with_public_raw("access_token.pub"),
            ),
            (
                key_id::REFRESH,
                KeyFile::new().with_public_raw("refresh_token.pub"),
            ),
            (key_id::ID, KeyFile::new().with_public_raw("id_token.pub")),
            (key_id::TMP, KeyFile::new().with_public_raw("tmp_token.pub")),
            (
                key_id::CSRF,
                KeyFile::new().with_public_raw("csrf_token.pub"),
            ),
        ],
    };

    KeyStore::from_config(ks_config).await.map_err(Error::from)
}
