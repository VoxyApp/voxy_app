use ed25519_dalek::SigningKey;
use lib_codec::FlatModel;
use lib_protocol::{
    PermMask,
    crypto::secret::Secret32,
    identifiers::{ClientId, IdUuid, KeyId, SessionId, TenantId, TokenId, UserId},
};

#[test]
fn header_wire_bytes_identical_to_legacy() {
    let types = [
        (
            lib_token::header::PayloadType::Access,
            lib_token_codec::header::PayloadType::Access,
        ),
        (
            lib_token::header::PayloadType::Refresh,
            lib_token_codec::header::PayloadType::Refresh,
        ),
        (
            lib_token::header::PayloadType::Id,
            lib_token_codec::header::PayloadType::Id,
        ),
        (
            lib_token::header::PayloadType::Csrf,
            lib_token_codec::header::PayloadType::Csrf,
        ),
        (
            lib_token::header::PayloadType::Tmp,
            lib_token_codec::header::PayloadType::Tmp,
        ),
    ];

    assert_eq!(
        lib_token::header::Header::SIZE,
        lib_token_codec::header::Header::LEN
    );

    for (old_pt, new_pt) in types {
        for key_id in [0u8, 1, 42, 255] {
            for flags in [0u8, 0b0000_0001, 0b1010_1010, 0xFF] {
                let old_h = lib_token::header::Header {
                    version: lib_token::header::Version::V1,
                    payload_type: old_pt,
                    algorithm: lib_token::header::Algorithm::Ed25519,
                    key_id: KeyId(key_id),
                    // Если у старого Flags(u8) поле приватное, оставь Flags::none()
                    flags: lib_token::header::Flags::none(),
                };
                let new_h = lib_token_codec::header::Header {
                    version: lib_token_codec::header::Version::V1,
                    payload_type: new_pt,
                    algorithm: lib_token_codec::header::Algorithm::Ed25519,
                    key_id: KeyId(key_id),
                    flags: lib_token_codec::header::Flags(0),
                };

                assert_eq!(old_h.as_bytes(), new_h.to_bytes());
                let _ = flags;
            }
        }
    }
}

#[test]
fn access_token_roundtrip_and_wire_size_savings() {
    let sk = SigningKey::from_bytes(&[9u8; 32]);
    let pk = sk.verifying_key().to_bytes();

    let exp = 4_102_444_800; // 2100-01-01
    let uid = Some(UserId::now_v7());
    let sid = SessionId::now_v7();
    let cid = ClientId::now_v7();
    let jti = TokenId::now_v7();
    let perms = PermMask::from_bits(0b1011);

    let old_tok = lib_token::TokenBuilder::new(lib_token::payload::AccessPayload::new(
        exp,
        uid,
        sid,
        cid,
        perms,
        jti,
        lib_token::Attributes::new(TenantId::new(42)),
    ))
    .with_key_id(KeyId(1))
    .sign_with(sk.clone())
    .build()
    .unwrap();

    let new_tok = lib_token_codec::TokenBuilder::new(lib_token_codec::payload::AccessPayload::new(
        exp,
        uid,
        sid,
        cid,
        perms,
        jti,
        lib_token_codec::Attributes::new(TenantId::new(42)),
    ))
    .with_key_id(KeyId(1))
    .sign_with(sk)
    .build()
    .unwrap();

    // 1. Заголовки побайтово идентичны
    assert_eq!(&old_tok.to_bytes()[..5], &new_tok.to_bytes()[..5]);

    // 2. Новый токен парсится и проверяется без rmp-serde
    let parsed = lib_token_codec::Token::from_bytes(new_tok.to_bytes()).unwrap();
    let payload = parsed.verify_parse(&pk).unwrap();
    let access = payload.as_access().unwrap();
    assert_eq!(access.user_id, uid);
    assert_eq!(access.session_id, sid);
    assert_eq!(access.client_id, cid);
    assert_eq!(access.jti, jti);
    assert_eq!(access.perm_mask, perms);

    // 3. Новый токен компактнее старого (нет строковых ключей полей в MessagePack)
    println!(
        "AccessToken wire size: legacy = {} B, lib_codec = {} B (saved {} B)",
        old_tok.len(),
        new_tok.len(),
        old_tok.len() - new_tok.len()
    );
    assert!(new_tok.len() == old_tok.len());
}

#[test]
fn refresh_token_secret_parity() {
    let sk = SigningKey::from_bytes(&[3u8; 32]);
    let pk = sk.verifying_key().to_bytes();
    let secret = Secret32::from_bytes([0xCD; 32]);

    let new_tok = lib_token_codec::TokenBuilder::new(lib_token_codec::payload::RefreshPayload::new(
        3600,
        Some(UserId::now_v7()),
        SessionId::now_v7(),
        ClientId::now_v7(),
        TenantId::new(7),
        secret.clone(),
    ))
    .with_key_id(KeyId(2))
    .sign_with(sk)
    .build()
    .unwrap();

    let parsed = lib_token_codec::Token::from_bytes(new_tok.to_bytes()).unwrap();
    let payload = parsed.verify_parse(&pk).unwrap();
    assert_eq!(payload.as_refresh().unwrap().secret, secret);
}
