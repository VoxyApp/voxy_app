use lib_web::oauth2::validate;
use service_auth::service_config;
use service_auth::{Error, Result};
use std::collections::HashSet;
use tokio::fs::{File, OpenOptions};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, BufWriter};
use tracing::{debug, info};
use tracing_subscriber::EnvFilter;
use validator::ValidationErrors;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .without_time()
        .with_target(false)
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    let filename = &service_config().PWD_COMMON_FILENAME;
    let output_filename = format!("{}.filtered", filename); // Новый файл для отфильтрованных паролей

    info!("Loading common passwords from: {}", filename);

    // Открываем файл для чтения
    let file = File::open(&filename)
        .await
        .map_err(|_| Error::CommonPasswordsFileNotExists)?;

    let reader = BufReader::new(file);
    let mut lines = reader.lines();

    // Открываем файл для записи отфильтрованных паролей
    let output_file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&output_filename)
        .await?;

    let mut writer = BufWriter::new(output_file);
    let mut passwords = HashSet::new();
    let mut line_count = 0;
    let mut empty_lines = 0;
    let mut invalid_lines = 0;

    // Читаем построчно
    while let Some(line) = lines.next_line().await? {
        line_count += 1;

        let trimmed = line.trim();

        // Пропускаем пустые строки и комментарии
        if trimmed.is_empty() || trimmed.starts_with('#') {
            empty_lines += 1;
            continue;
        }

        // Валидируем пароль
        let mut errors = ValidationErrors::new();
        validate::password(&mut errors, trimmed, false);

        // Пропускаем невалидные пароли
        if !errors.is_empty() {
            invalid_lines += 1;
            debug!("Skipping invalid password: '{}'", trimmed);
            continue;
        }

        // Добавляем в HashSet и записываем в файл
        let password_lower = trimmed.to_lowercase();
        if passwords.insert(password_lower.clone()) {
            writer.write_all(password_lower.as_bytes()).await?;
            writer.write_all(b"\n").await?;
        }
    }

    // Не забудьте сбросить буфер
    writer.flush().await?;

    info!(
        "Loaded {} common passwords from {} (total lines: {}, empty: {}, invalid: {})",
        passwords.len(),
        filename,
        line_count,
        empty_lines,
        invalid_lines
    );

    info!("Filtered passwords saved to: {}", output_filename);

    Ok(())
}
