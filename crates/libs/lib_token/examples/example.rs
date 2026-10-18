use lib_protocol::{
    PermMask,
    crypto::random::Random,
    identifiers::{ClientId, IdUuid, KeyId, SessionId, TenantId, TokenId, UserId},
};
use lib_token::{
    Attributes, Token,
    keystore::{KeyFile, KeyStore, KeyStoreConfig},
    payload::{AccessPayload, PayloadTrait},
};
use std::path::PathBuf;

use lib_utils::time::{Instant, SystemTime, UNIX_EPOCH};

#[cfg(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
))]
use tokio_with_wasm as tokio;

#[cfg(not(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
)))]
use tokio;

pub type Result<T> = core::result::Result<T, Box<dyn std::error::Error>>;

#[tokio::main]
async fn main() -> Result<()> {
    let total_start = Instant::now();

    // =========================================================================
    // 1. ЗАГРУЗКА КЛЮЧЕЙ (через KeyStore)
    // =========================================================================

    println!("🔑 Загрузка ключей из файлов");

    let key_id = KeyId(1);

    let ks_config = KeyStoreConfig {
        keys_dir: PathBuf::from("./keys"),
        keys: vec![(
            key_id,
            KeyFile::new()
                .with_private_raw("access_token.key")
                .with_public_raw("access_token.pub"),
        )],
    };

    // Создаем KeyStore и добавляем ключи
    let start = Instant::now();
    let keystore = KeyStore::from_config(ks_config).await?;
    let end = start.elapsed();

    println!("✅ Ключи загружены в KeyStore за {:?}", end);

    // =========================================================================
    // 2. СОЗДАНИЕ PAYLOAD
    // =========================================================================

    println!("\n📦 Создание payload:");

    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;

    let client_id = ClientId::now_v7();
    let user_id = UserId::now_v7();
    let session_id = SessionId::now_v7();
    let tenant_id = TenantId::rand();
    let ttl = 3600; // 1 час

    // Права доступа (битовая маска)
    let permissions = PermMask::from_bits(
        (1 << 0) | // READ
        (1 << 1), // WRITE
    );

    let attributes = Attributes::new(tenant_id);

    let payload = AccessPayload::new(
        now + ttl,
        Some(user_id),
        session_id,
        client_id,
        permissions,
        TokenId::now_v7(),
        attributes,
    );

    println!("   user_id: {}", user_id);
    println!("   session_id: {}", session_id);
    println!("   client_id: {}", payload.client_id);
    println!("   exp: {}", payload.exp);
    println!("   iat: {:?}", payload.iat());
    println!("   permissions: {:b}", payload.perm_mask.0);
    println!("   attributes: {:?}", payload.attributes);

    // =========================================================================
    // 3. СОЗДАНИЕ ТОКЕНА (ЧЕРЕЗ KEYSTORE)
    // =========================================================================

    println!("\n🔐 Создание токена:");

    let token = keystore.sign_token(key_id, payload)?;

    println!("   Размер: {} байт", token.len());
    println!("   Header: {:?}", token.header());
    println!("   Signature: {}", token.signature());

    // Разные форматы вывода
    println!("\n📄 Форматы токена:");
    #[cfg(feature = "b64")]
    {
        println!("   Base64: {}", token.to_base64());
    }
    println!("   Hex: {}", token.to_hex());

    // =========================================================================
    // 4. ВЕРИФИКАЦИЯ ТОКЕНА
    // =========================================================================

    println!("\n✅ Верификация:");

    let verified_payload = keystore.verify_token(&token)?;

    match verified_payload {
        lib_token::payload::Payload::Access(access) => {
            println!("   Тип: Access");
            println!("   user_id: {:?}", access.user_id);
            println!("   session_id: {}", access.session_id);
            println!("   exp: {}", access.exp);
            println!("   iat: {:?}", access.iat());
            println!("   permissions: {:b}", access.perm_mask.0);
        }
        _ => println!("   Неожиданный тип токена"),
    }

    // =========================================================================
    // 5. ПРОВЕРКА ПРАВ
    // =========================================================================

    println!("\n🔒 Проверка прав:");

    // Извлекаем payload для проверки прав
    if let lib_token::payload::Payload::Access(access) = verified_payload {
        let read_perm = PermMask::from_bits(1 << 0);
        let write_perm = PermMask::from_bits(1 << 1);
        let delete_perm = PermMask::from_bits(1 << 2);

        println!("   can read: {}", access.has_permission(read_perm));
        println!("   can write: {}", access.has_permission(write_perm));
        println!("   can delete: {}", access.has_permission(delete_perm));
    }

    // =========================================================================
    // 6. РАБОТА С РАЗНЫМИ ФОРМАТАМИ
    // =========================================================================

    println!("\n🔄 Работа с разными форматами:");

    // Base64 -> Token
    #[cfg(feature = "b64")]
    {
        let token_from_base64 = Token::from_base64(&token.to_base64())?;
        println!("   Base64 -> Token: {} байт", token_from_base64.len());
    }

    // Hex -> Token
    let token_from_hex = Token::from_hex(&token.to_hex())?;
    println!("   Hex -> Token: {} байт", token_from_hex.len());

    #[cfg(feature = "json")]
    {
        // JSON представление (для отладки)
        println!("\n📋 JSON представление:");
        println!("{}", serde_json::to_string_pretty(&token.to_json()?)?);
    }

    // =========================================================================
    // 7. ПРОВЕРКА СРОКА ДЕЙСТВИЯ
    // =========================================================================

    println!("\n⏰ Срок действия:");

    if let lib_token::payload::Payload::Access(access) = verified_payload {
        println!("   valid now: {}", access.is_valid_now());
        println!("   remaining TTL: {} seconds", access.remaining_ttl());
        println!(
            "   will be expired in 4000 seconds: {}",
            access.is_expired(now + 4000)
        );
    }

    let total_elapsed = total_start.elapsed();
    println!("Completed per: {:?}", total_elapsed);

    Ok(())
}
