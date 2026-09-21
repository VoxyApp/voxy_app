// examples/generate_cert.rs
use anyhow::Result;
use rcgen::generate_simple_self_signed;
use std::fs;

fn main() -> Result<()> {
    // Создаем папку для сертификатов
    fs::create_dir_all(".certs")?;

    // Генерируем самоподписанный сертификат
    let subject_alt_names = vec!["localhost".to_string()];
    let cert = generate_simple_self_signed(subject_alt_names)?;

    // Сохраняем сертификат
    fs::write(".certs/cert.pem", cert.cert.pem())?;
    fs::write(".certs/key.pem", cert.signing_key.serialize_pem())?;

    println!("✅ Сертификаты сгенерированы в папку certs/");
    Ok(())
}
