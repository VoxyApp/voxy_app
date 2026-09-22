use std::{collections::HashSet, sync::OnceLock};
use tracing::warn;

static COMMON_PASSWORDS: OnceLock<HashSet<String>> = OnceLock::new();

pub fn init_common_passwords(passwords: HashSet<String>) {
    match COMMON_PASSWORDS.set(passwords) {
        Ok(_) => (),
        Err(_) => {
            warn!("Common passwords already initialized");
        }
    }
}

pub fn is_common_password(password: &str) -> bool {
    COMMON_PASSWORDS
        .get()
        .expect("Common passwords not initialized")
        .contains(&password.to_lowercase())
}
