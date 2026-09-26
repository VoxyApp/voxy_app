//! Shared test fixtures.
//!
//! Доступен только под `#[cfg(test)]`. Никакой бизнес-логики, только
//! создание сущностей в БД и сборка сервисов для тестов.
//!
//! Все функции принимают `&PgPool` — каждый `#[sqlx::test]` создаёт
//! свежую тестовую БД, так что изоляция обеспечена фреймворком.

#![cfg(test)]

use std::sync::Arc;

use chrono::Utc;
use grapple_db::redis::Client as RedisClient;
use lib_crypto::random::{Random, TryRandom};
use lib_crypto::sym::StateCrypto;
use lib_protocol::identifiers::SessionId;
use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{ClientId, IdUuid, TenantId, UserId},
    uuid,
};
use lib_sqlx::sqlx::PgPool;
use lib_token::{
    Attributes,
    keystore::{KeyFile, KeyStore, KeyStoreConfig},
};
use tower_cookies::cookie::CookieJar;

use crate::{
    db::models::{
        client::DbClient, role::DbRole, tenant::DbTenant, user::DbUser, user_roles::DbUserRole,
    },
    oauth2::SessionSecret,
    services::{
        ClientService, OAuth2Service, SessionService, TokenService, UserService, ValidatedUser,
    },
    state::Hashers,
};

// =============================================================
// Tenants
// =============================================================

/// Создать тенант с данным subdomain. `id` назначается БД (identity).
pub async fn make_tenant(pool: &PgPool, subdomain: &str) -> TenantId {
    let id = DbTenant::insert(
        pool,
        DbTenant {
            id: 0,
            subdomain: subdomain.into(),
            name: subdomain.into(),
            owner_id: None,
            is_deleted: false,
            created_at: Utc::now(),
            updated_at: None,
        },
    )
    .await
    .expect("insert tenant");

    TenantId::new(id as u32)
}

// =============================================================
// Clients
// =============================================================

/// Публичный клиент с `PermMask::all()`. Никаких redirect_uris по умолчанию —
/// используй `with_redirect_uris` или `make_client_full`.
pub async fn make_client(pool: &PgPool, tenant: TenantId) -> ClientId {
    make_client_with_perms(pool, tenant, PermMask::all()).await
}

/// Публичный клиент с указанными `perms` и одним redirect_uri `https://example.com/cb`.
pub async fn make_client_with_perms(pool: &PgPool, tenant: TenantId, perms: PermMask) -> ClientId {
    make_client_full(
        pool,
        tenant,
        perms,
        false, // is_private
        false, // require_consent
        vec!["https://example.com/cb".into()],
        None, // secret_hash
        None, // secret_salt
    )
    .await
}

/// Приватный клиент с указанным `secret_hash`/`secret_salt` (например, из `HashHasher`).
pub async fn make_private_client(
    pool: &PgPool,
    tenant: TenantId,
    secret_hash: String,
    secret_salt: Option<uuid::Uuid>,
) -> ClientId {
    make_client_full(
        pool,
        tenant,
        PermMask::all(),
        true,
        false,
        vec!["https://example.com/cb".into()],
        Some(secret_hash),
        secret_salt,
    )
    .await
}

/// Полный конструктор клиента — на случай нестандартных тестов.
#[allow(clippy::too_many_arguments)]
pub async fn make_client_full(
    pool: &PgPool,
    tenant: TenantId,
    perms: PermMask,
    is_private: bool,
    require_consent: bool,
    redirect_uris: Vec<String>,
    secret_hash: Option<String>,
    secret_salt: Option<uuid::Uuid>,
) -> ClientId {
    let id = DbClient::insert(
        pool,
        DbClient {
            tenant_id: tenant.as_u32() as i64,
            id: uuid::Uuid::nil(),
            perms: perms.to_bytes(),
            is_private,
            require_consent,
            is_active: true,
            app_name: "test".into(),
            description: None,
            base_url: None,
            website_url: None,
            redirect_uris,
            allowed_subdomains: vec![],
            developer_id: None,
            secret_hash,
            secret_salt,
            created_at: Utc::now(),
            created_by: uuid::Uuid::nil(),
            updated_at: None,
            updated_by: None,
        },
    )
    .await
    .expect("insert client");

    ClientId::from_uuid(id)
}

/// Хешировать client_secret для `make_private_client`.
pub async fn hash_client_secret(secret: &[u8]) -> (String, Option<uuid::Uuid>) {
    let hashers = Hashers::from_config().unwrap();
    let content = grapple_pwd::ContentToHash::with_random_salt(
        lib_protocol::bytes::Bytes::copy_from_slice(secret),
    );
    let salt = content.salt;
    let hash = hashers
        .client_secret
        .hash(content)
        .await
        .expect("hash client secret");
    (hash, salt)
}

// =============================================================
// Users
// =============================================================

/// Юзер с `is_active=true`, `is_deleted=false`, без пароля.
pub async fn make_user(pool: &PgPool, tenant: TenantId) -> UserId {
    make_user_full(pool, tenant, "alice", None, None, true, false).await
}

/// Юзер с заданным username и (опциональным) хешем пароля.
pub async fn make_user_with_password(
    pool: &PgPool,
    tenant: TenantId,
    username: &str,
    password: &[u8],
) -> UserId {
    let hashers = Hashers::from_config().unwrap();
    let content = grapple_pwd::ContentToHash::with_random_salt(
        lib_protocol::bytes::Bytes::copy_from_slice(password),
    );
    let salt = content.salt;
    let hash = hashers.pwd.hash(content).await.expect("hash pwd");

    make_user_full(pool, tenant, username, Some(hash), salt, true, false).await
}

/// Полный конструктор юзера.
#[allow(clippy::too_many_arguments)]
pub async fn make_user_full(
    pool: &PgPool,
    tenant: TenantId,
    username: &str,
    pwd_hash: Option<String>,
    pwd_salt: Option<uuid::Uuid>,
    is_active: bool,
    is_deleted: bool,
) -> UserId {
    let id = DbUser::insert(
        pool,
        DbUser {
            tenant_id: tenant.as_u32() as i64,
            id: uuid::Uuid::nil(),
            username: username.into(),
            emails: vec![],
            region: Region::Europe as i16,
            trust_level: TrustLevel::User as i16,
            flags: 0,
            is_active,
            is_deleted,
            pwd_hash,
            pwd_salt,
            created_at: Utc::now(),
            updated_at: None,
            deleted_at: None,
            deleted_by: None,
        },
    )
    .await
    .expect("insert user");

    UserId::from_uuid(id)
}

// =============================================================
// Roles
// =============================================================

/// Роль с данным набором бит. Возвращает `role_id`.
pub async fn make_role(pool: &PgPool, tenant: TenantId, perms: u128) -> uuid::Uuid {
    make_role_titled(
        pool,
        tenant,
        &format!("role-{}", uuid::Uuid::now_v7()),
        perms,
    )
    .await
}

pub async fn make_role_titled(
    pool: &PgPool,
    tenant: TenantId,
    title: &str,
    perms: u128,
) -> uuid::Uuid {
    DbRole::insert(
        pool,
        DbRole {
            tenant_id: tenant.as_u32() as i64,
            id: uuid::Uuid::nil(),
            title: title.into(),
            description: None,
            perms: perms.to_le_bytes(),
            created_at: Utc::now(),
            created_by: uuid::Uuid::nil(),
            updated_at: None,
            updated_by: None,
        },
    )
    .await
    .expect("insert role")
}

/// Создать роль с perms и сразу привязать её к юзеру.
pub async fn link_role(
    pool: &PgPool,
    tenant: TenantId,
    user: UserId,
    role_perms: u128,
) -> uuid::Uuid {
    let role_id = make_role(pool, tenant, role_perms).await;
    attach_role(pool, tenant, user, role_id).await;
    role_id
}

/// Привязать существующую роль к юзеру.
pub async fn attach_role(pool: &PgPool, tenant: TenantId, user: UserId, role_id: uuid::Uuid) {
    DbUserRole::insert(
        pool,
        DbUserRole {
            tenant_id: tenant.as_u32() as i64,
            user_id: user.as_uuid(),
            role_id,
            created_at: Utc::now(),
            created_by: uuid::Uuid::nil(),
            updated_at: None,
            updated_by: None,
        },
    )
    .await
    .expect("attach role");
}

/// Отвязать роль от юзера.
pub async fn detach_role(pool: &PgPool, tenant: TenantId, user: UserId, role_id: uuid::Uuid) {
    DbUserRole::delete_by_pk(pool, tenant.as_u32() as i64, user.as_uuid(), role_id)
        .await
        .expect("detach role");
}

// =============================================================
// ValidatedUser
// =============================================================

pub fn attrs(tenant: TenantId) -> Attributes {
    Attributes {
        tenant_id: tenant,
        region: Region::Europe,
        trust_level: TrustLevel::User,
        flags: Flags(0),
        _reserved: 0,
    }
}

pub fn validated(user_id: UserId, tenant: TenantId, perms: PermMask) -> ValidatedUser {
    ValidatedUser {
        id: user_id,
        username: "alice".into(),
        perms,
        attributes: attrs(tenant),
    }
}

// =============================================================
// KeyStore
// =============================================================

pub const fn test_key_ids() -> [lib_protocol::identifiers::KeyId; 5] {
    [
        crate::consts::key_id::ACCESS,
        crate::consts::key_id::REFRESH,
        crate::consts::key_id::ID,
        crate::consts::key_id::CSRF,
        crate::consts::key_id::TMP,
    ]
}

pub async fn make_keystore() -> Arc<KeyStore> {
    use ed25519_dalek::SigningKey;
    use rand::RngExt;

    let tmp = tempfile::tempdir().expect("tempdir");

    let mut keys = Vec::new();
    for id in test_key_ids() {
        let mut seed = [0u8; 32];
        lib_crypto::random::rng().fill(&mut seed);
        let signing_key = SigningKey::from_bytes(&seed);
        let pub_key = signing_key.verifying_key();

        keys.push((
            id,
            KeyFile::new()
                .with_public_loaded(pub_key.to_bytes())
                .with_private_loaded(signing_key.to_bytes()),
        ));
    }

    Arc::new(
        KeyStore::from_config(KeyStoreConfig {
            keys_dir: tmp.path().into(),
            keys,
        })
        .await
        .expect("KeyStore::from_config"),
    )
}

// =============================================================
// Services
// =============================================================

pub fn make_hashers() -> Hashers {
    Hashers::from_config().expect("Hashers::from_config")
}

pub fn make_user_service(pool: PgPool) -> UserService {
    UserService::new(pool, make_hashers().pwd)
}

pub fn make_client_service(pool: PgPool) -> ClientService {
    ClientService::new(pool, make_hashers().client_secret)
}

pub fn make_session_service(pool: PgPool) -> SessionService {
    SessionService::new(pool)
}

pub async fn make_token_service() -> TokenService {
    TokenService::new(make_keystore().await)
}

pub async fn make_oauth2_service(pool: PgPool, redis: Arc<RedisClient>) -> OAuth2Service {
    let hashers = make_hashers();
    let users = Arc::new(UserService::new(pool.clone(), hashers.pwd.clone()));
    let clients = Arc::new(ClientService::new(
        pool.clone(),
        hashers.client_secret.clone(),
    ));
    let sessions = Arc::new(SessionService::new(pool.clone()));
    let tokens = Arc::new(TokenService::new(make_keystore().await));
    let crypto = StateCrypto::random();

    OAuth2Service::new(users, clients, sessions, tokens, redis, crypto)
}

// =============================================================
// Session helpers
// =============================================================

pub const DEFAULT_SESSION_PERMS: PermMask = PermMask::from_bits(0b1111);

pub fn make_session_secret() -> SessionSecret {
    SessionSecret::try_rand().expect("session secret")
}

// =============================================================
// Redis
// =============================================================

pub async fn make_redis() -> Arc<RedisClient> {
    Arc::new(RedisClient::default().await.expect("redis"))
}

// =============================================================
// OAuth2 state helpers
// =============================================================

use lib_auth::{
    CodeChallengeMethod, CodeVerifier, Nonce, Prompt, RedirectUri, ResponseType, State,
};
use tower_cookies::Cookies;

use crate::oauth2::{AuthorizeFirstParams, PackedAuthorizeState, StateSecret, TokenSecret};

/// Пустой `Cookies` для тестов.
pub fn empty_cookies() -> Cookies {
    Cookies::default()
}

/// Валидные `AuthorizeFirstParams` для указанного client.
///
/// `prompt` по умолчанию `None`. `redirect_uri` — `https://example.com/cb`,
/// который есть у клиентов из `make_client*`.
pub fn authorize_params(
    client: ClientId,
    prompt: Option<Prompt>,
    perms: Option<PermMask>,
) -> AuthorizeFirstParams {
    let (_, challenge) = CodeChallengeMethod::S256.generate().unwrap();

    AuthorizeFirstParams {
        client_id: client,
        response_type: ResponseType::Code,
        redirect_uri: RedirectUri::from_str("https://example.com/cb"),
        state: State::try_rand().unwrap(),
        prompt,
        perms,
        nonce: None,
        code_challenge: challenge,
        code_challenge_method: CodeChallengeMethod::S256,
    }
}

/// Собрать `PackedAuthorizeState` и записать `auth_secret` в `cookies`.
///
/// Возвращает `packed` строку, которую можно передать в `handle_continue`.
pub fn make_packed_authorize_state(
    svc: &OAuth2Service,
    cookies: &Cookies,
    tenant: TenantId,
    client: ClientId,
    user_id: UserId,
    prompt: Prompt,
    is_confirmed: bool,
) -> (String, CodeVerifier) {
    let secret = StateSecret::try_rand().unwrap();
    crate::web::cookie::set_auth_secret(cookies, &secret);

    // Генерим пару verifier/challenge явно
    let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

    let params = AuthorizeFirstParams {
        client_id: client,
        response_type: ResponseType::Code,
        redirect_uri: RedirectUri::from_str("https://example.com/cb"),
        state: State::try_rand().unwrap(),
        prompt: Some(prompt),
        perms: None,
        nonce: None,
        code_challenge: challenge,
        code_challenge_method: CodeChallengeMethod::S256,
    };

    let mut state = PackedAuthorizeState::new(params, &secret).unwrap();
    state = state
        .with_user(user_id, PermMask::from_bits(0b0001), attrs(tenant), &secret)
        .unwrap();

    if is_confirmed {
        state = state
            .with_consent(PermMask::from_bits(0b0001), &secret)
            .unwrap();
    }

    (state.pack(svc.crypto()).unwrap(), verifier)
}

/// Собрать `Ctx` для тестов (используется в `handle_authorize_first`).
pub fn ctx_for(user_id: UserId, client_id: ClientId, tenant: TenantId) -> crate::ctx::Ctx {
    crate::ctx::Ctx {
        user_id: Some(user_id),
        client_id,
        session_id: SessionId::now_v7(),
        attributes: attrs(tenant),
        perms: PermMask::from_bits(0b0001),
    }
}

/// Собрать полноценный `AppState` для интеграционных тестов.
pub async fn make_app_state(pool: PgPool) -> crate::state::AppState {
    let redis = make_redis().await;
    let ks = make_keystore().await;
    let crypto = StateCrypto::random();
    let tenants = crate::web::TenantCache::new();
    let allowed = std::sync::Arc::new(crate::web::AllowedClients::default());

    crate::state::AppState::new(pool, redis, ks, crypto, tenants, allowed).expect("AppState::new")
}
