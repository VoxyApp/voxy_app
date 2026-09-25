//! Common password check.
//!
//! Загружается один раз при старте из `PWD_COMMON_FILENAME`.
//! `is_common_password` — регистронезависимая проверка.
//!
//! Глобальный `OnceLock`, потому что список одинаков для всех запросов
//! и не зависит от `AppState`. Инициализируется в `main` до старта сервера.

use std::collections::HashSet;
use std::sync::OnceLock;
use tracing::warn;

static COMMON_PASSWORDS: OnceLock<HashSet<String>> = OnceLock::new();

/// Инициализировать список. Повторный вызов — no-op с warning.
pub fn init_common_passwords(passwords: HashSet<String>) {
    if COMMON_PASSWORDS.set(passwords).is_err() {
        warn!("common passwords already initialized");
    }
}

/// Проверить пароль. Паникует, если `init_common_passwords` не вызван
pub fn is_common_password(password: &str) -> bool {
    COMMON_PASSWORDS
        .get()
        .expect("common passwords not initialized")
        .contains(&password.to_lowercase())
}

/// Загрузить из файла: построчно, `#` — комментарий, trim, lowercase.
pub async fn load_common_passwords(path: &str) -> crate::Result<HashSet<String>> {
    use tokio::fs::File;
    use tokio::io::{AsyncBufReadExt, BufReader};

    let file = File::open(path).await.map_err(crate::Error::Io)?;
    let reader = BufReader::new(file);
    let mut lines = reader.lines();

    let mut set = HashSet::new();
    let mut total = 0usize;
    let mut skipped = 0usize;

    while let Some(line) = lines.next_line().await.map_err(crate::Error::Io)? {
        total += 1;
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            skipped += 1;
            continue;
        }
        set.insert(trimmed.to_lowercase());
    }

    if set.is_empty() {
        return Err(crate::Error::Internal(format!(
            "common passwords file '{path}' is empty"
        )));
    }

    tracing::info!(
        path,
        loaded = set.len(),
        total,
        skipped,
        "common passwords loaded"
    );

    Ok(set)
}
