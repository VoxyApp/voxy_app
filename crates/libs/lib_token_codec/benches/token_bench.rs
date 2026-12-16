// benches/token_bench.rs
use bytes::Bytes;
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use ed25519_dalek::{Signer, SigningKey};
use lib_protocol::PermMask;
use lib_protocol::crypto::random::Random;
use lib_protocol::identifiers::{ClientId, IdUuid, KeyId, SessionId, TenantId, TokenId, UserId};
use lib_token_codec::header::Flags;
use lib_token_codec::{
    Attributes, Token,
    header::{Algorithm, Header, PayloadType, Version},
    payload::AccessPayload,
    signature::Signature,
};
use rand::Rng;
use std::hint::black_box;
use lib_utils::time::Duration;

// =============================================================================
// SETUP
// =============================================================================

struct BenchContext {
    token: Token,
    token_bytes: Bytes,
    raw_hex: String,
    raw_base64: String,
    public_key: [u8; 32],
}

fn setup() -> BenchContext {
    // Генерируем ключи
    let mut seed = [0u8; 32];
    rand::rng().fill_bytes(&mut seed);
    let signing_key = SigningKey::from_bytes(&seed);
    let verifying_key = signing_key.verifying_key();
    let public_key = verifying_key.to_bytes();

    // Создаём header
    let header = Header {
        version: Version::V1,
        payload_type: PayloadType::Access,
        algorithm: Algorithm::Ed25519,
        key_id: KeyId(1),
        flags: Flags::none(),
    };

    // Создаём payload
    let now = lib_utils::time::SystemTime::now()
        .duration_since(lib_utils::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;

    let payload = AccessPayload::new(
        now + 3600,
        Some(UserId::now_v7()),
        SessionId::now_v7(),
        ClientId::now_v7(),
        PermMask::from_bits((1 << 0) | (1 << 1)),
        TokenId::now_v7(),
        Attributes::new(TenantId::rand()),
    );

    let payload_bytes = lib_codec::encode(&payload).unwrap();

    // Подписываем (header + payload)
    let mut data_to_sign = Vec::new();
    data_to_sign.extend_from_slice(&header.to_bytes());
    data_to_sign.extend_from_slice(&payload_bytes);

    let signature_bytes = signing_key.sign(&data_to_sign).to_bytes();
    let signature = Signature::from_slice(&signature_bytes).unwrap();

    // Собираем токен
    let mut token_bytes_vec = Vec::new();
    token_bytes_vec.extend_from_slice(&header.to_bytes());
    token_bytes_vec.extend_from_slice(&payload_bytes);
    token_bytes_vec.extend_from_slice(signature.as_ref());

    let token_bytes = Bytes::from(token_bytes_vec);
    let token = Token::from_bytes(token_bytes.clone()).unwrap();

    let raw_hex = token.to_hex();
    let raw_base64 = token.to_base64();

    BenchContext {
        token,
        token_bytes,
        raw_hex,
        raw_base64,
        public_key,
    }
}

// =============================================================================
// BENCH 1: HEADER PARSING
// =============================================================================

fn bench_header_parsing(c: &mut Criterion) {
    let ctx = setup();
    let header_bytes = &ctx.token_bytes[..Header::SIZE];

    let mut group = c.benchmark_group("header");

    group.bench_function("from_slice", |b| {
        b.iter(|| Header::from_bytes(black_box(header_bytes)))
    });

    group.bench_function("from_bytes", |b| {
        let arr: &[u8; Header::SIZE] = header_bytes.try_into().unwrap();
        b.iter(|| Header::from_bytes(black_box(arr)))
    });

    group.bench_function("extract_remain", |b| {
        b.iter(|| Header::from_bytes(black_box(&ctx.token_bytes)))
    });

    group.finish();
}

// =============================================================================
// BENCH 2: TOKEN PARSING
// =============================================================================

fn bench_token_parsing(c: &mut Criterion) {
    let ctx = setup();

    let mut group = c.benchmark_group("token_parse");
    group.throughput(Throughput::Bytes(ctx.token_bytes.len() as u64));

    group.bench_function("from_bytes", |b| {
        b.iter(|| Token::from_bytes(black_box(ctx.token_bytes.clone())))
    });

    group.bench_function("from_hex", |b| {
        b.iter(|| Token::from_hex(black_box(&ctx.raw_hex)))
    });

    group.bench_function("from_base64", |b| {
        b.iter(|| Token::from_base64(black_box(&ctx.raw_base64)))
    });

    group.bench_function("from_bytes_validate", |b| {
        b.iter(|| {
            Token::from_bytes_validate(
                black_box(ctx.token_bytes.clone()),
                black_box(&ctx.public_key),
            )
        })
    });

    group.finish();
}

// =============================================================================
// BENCH 3: VERIFICATION
// =============================================================================

fn bench_verify(c: &mut Criterion) {
    let ctx = setup();

    let mut group = c.benchmark_group("verify");

    group.bench_function("verify", |b| {
        b.iter(|| ctx.token.verify(black_box(&ctx.public_key)))
    });

    group.bench_function("verify_parse", |b| {
        b.iter(|| ctx.token.verify_parse(black_box(&ctx.public_key)))
    });

    group.finish();
}

// =============================================================================
// BENCH 4: PAYLOAD PARSING
// =============================================================================

fn bench_payload(c: &mut Criterion) {
    let ctx = setup();

    let mut group = c.benchmark_group("payload");

    group.bench_function("parse_payload", |b| b.iter(|| ctx.token.parse_payload()));

    group.finish();
}

// =============================================================================
// BENCH 5: SERIALIZATION (обратные операции)
// =============================================================================

fn bench_serialization(c: &mut Criterion) {
    let ctx = setup();

    let mut group = c.benchmark_group("serialize");

    group.bench_function("to_bytes", |b| b.iter(|| ctx.token.to_bytes()));

    group.bench_function("to_hex", |b| b.iter(|| ctx.token.to_hex()));

    group.bench_function("to_base64", |b| b.iter(|| ctx.token.to_base64()));

    group.finish();
}

// =============================================================================
// BENCH 6: FULL CYCLE (end-to-end)
// =============================================================================

fn bench_full_cycle(c: &mut Criterion) {
    let ctx = setup();

    let mut group = c.benchmark_group("full_cycle");

    group.bench_function("parse_and_verify", |b| {
        b.iter(|| {
            let token = Token::from_bytes(black_box(ctx.token_bytes.clone())).unwrap();
            token.verify(black_box(&ctx.public_key)).unwrap();
        })
    });

    group.bench_function("parse_verify_parse_payload", |b| {
        b.iter(|| {
            let token = Token::from_bytes(black_box(ctx.token_bytes.clone())).unwrap();
            token.verify(black_box(&ctx.public_key)).unwrap();
            let _ = token.parse_payload().unwrap();
        })
    });

    group.finish();
}

// =============================================================================
// BENCH 7: SCALING (разные размеры payload)
// =============================================================================

fn bench_payload_sizes(c: &mut Criterion) {
    let mut group = c.benchmark_group("payload_size_scaling");

    for extra_bytes in [0, 64, 256, 1024, 4096] {
        // Генерируем токен с payload разного размера
        let mut seed = [0u8; 32];
        rand::rng().fill_bytes(&mut seed);
        let signing_key = SigningKey::from_bytes(&seed);
        let verifying_key = signing_key.verifying_key();
        let public_key = verifying_key.to_bytes();

        let header = Header {
            version: Version::V1,
            payload_type: PayloadType::Access,
            algorithm: Algorithm::Ed25519,
            key_id: KeyId(1),
            flags: Flags::none(),
        };

        // Payload с дополнительными данными
        let payload = vec![0u8; extra_bytes];

        let mut data_to_sign = Vec::new();
        data_to_sign.extend_from_slice(&header.to_bytes());
        data_to_sign.extend_from_slice(&payload);

        let signature_bytes = signing_key.sign(&data_to_sign).to_bytes();
        let signature = Signature::from_slice(&signature_bytes).unwrap();

        let mut token_bytes_vec = Vec::new();
        token_bytes_vec.extend_from_slice(&header.to_bytes());
        token_bytes_vec.extend_from_slice(&payload);
        token_bytes_vec.extend_from_slice(signature.as_ref());

        let token_bytes = Bytes::from(token_bytes_vec);

        group.throughput(Throughput::Bytes(token_bytes.len() as u64));
        group.bench_with_input(
            BenchmarkId::new("parse_and_verify", extra_bytes),
            &token_bytes,
            |b, bytes| {
                b.iter(|| {
                    let token = Token::from_bytes(black_box(bytes.clone())).unwrap();
                    token.verify(black_box(&public_key)).unwrap();
                })
            },
        );
    }

    group.finish();
}

// =============================================================================
// CRITERION CONFIG
// =============================================================================

criterion_group! {
    name = benches;
    config = Criterion::default()
        .sample_size(1000)
        .measurement_time(Duration::from_secs(10))
        .warm_up_time(Duration::from_secs(3));
    targets =
        bench_header_parsing,
        bench_token_parsing,
        bench_verify,
        bench_payload,
        bench_serialization,
        bench_full_cycle,
        bench_payload_sizes,
}

criterion_main!(benches);
