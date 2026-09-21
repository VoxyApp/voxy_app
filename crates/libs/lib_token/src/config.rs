use crate::Result;
use std::sync::OnceLock;
use tracing::warn;

static INSTANCE: OnceLock<TokenConfig> = OnceLock::new();

pub fn token_config() -> &'static TokenConfig {
    INSTANCE
        .get()
        .expect("TokenConfig not initialized. Call init_token_config() at startup.")
}

#[allow(non_snake_case, unused)]
#[derive(Debug, Default)]
pub struct TokenConfig {}

/// Constructors
impl TokenConfig {
    /// Returns config with default values
    pub fn default() -> Result<Self> {
        Ok(Self {})
    }

    pub fn init_from(cfg: Self) {
        if INSTANCE.set(cfg).is_err() {
            warn!("Token config was already configured");
        }
    }
}
