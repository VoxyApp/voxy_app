//! Shared test fixtures.
//!
//! Доступен только под `#[cfg(test)]`. Никакой бизнес-логики, только
//! создание сущностей в БД и сборка сервисов для тестов.
//!
//! Все функции принимают `&PgPool` — каждый `#[sqlx::test]` создаёт
//! свежую тестовую БД, так что изоляция обеспечена фреймворком.

#![cfg(test)]

use std::sync::Arc;

use crate::db::models::client::NewDbClient;
use crate::db::models::role::NewDbRole;
use crate::db::models::tenant::NewDbTenant;
use crate::db::models::user::NewDbUser;
use crate::db::models::user_roles::NewDbUserRole;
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
use grapple_db::redis::Client as RedisClient;
use lib_common::clients::ClientsCache;
use lib_common::tenants::TenantCache;
use lib_crypto::random::TryRandom;
use lib_crypto::sym::StateCrypto;
use lib_protocol::identifiers::{RoleId, SessionId};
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

// =============================================================
// Tenants
// =============================================================

/// Создать тенант с данным subdomain. `id` назначается БД (identity).
pub async fn make_tenant(pool: &PgPool, subdomain: &str) -> TenantId {
    DbTenant::insert(
        pool,
        NewDbTenant {
            subdomain: subdomain,
            name: subdomain,
            owner_id: None,
            is_deleted: false,
        },
    )
    .await
    .expect("insert tenant")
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
        &["https://example.com/cb".to_string()],
        None, // secret_hash
        None, // secret_salt
    )
    .await
}

/// Приватный клиент с указанным `secret_hash`/`secret_salt` (например, из `HashHasher`).
pub async fn make_private_client(
    pool: &PgPool,
    tenant: TenantId,
    secret_hash: &str,
    secret_salt: Option<uuid::Uuid>,
) -> ClientId {
    make_client_full(
        pool,
        tenant,
        PermMask::all(),
        true,
        false,
        &["https://example.com/cb".to_string()],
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
    redirect_uris: &[String],
    secret_hash: Option<&str>,
    secret_salt: Option<uuid::Uuid>,
) -> ClientId {
    DbClient::insert(
        pool,
        NewDbClient {
            tenant_id: tenant,
            perms: perms,
            is_private,
            require_consent,
            is_active: true,
            app_name: "test".into(),
            description: None,
            base_url: None,
            website_url: None,
            redirect_uris,
            allowed_subdomains: &[],
            developer_id: None,
            secret_hash,
            secret_salt,
            created_by: UserId::from_u128(0),
        },
    )
    .await
    .expect("insert client")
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

    make_user_full(pool, tenant, username, Some(&hash), salt, true, false).await
}

/// Полный конструктор юзера.
#[allow(clippy::too_many_arguments)]
pub async fn make_user_full(
    pool: &PgPool,
    tenant: TenantId,
    username: &str,
    pwd_hash: Option<&str>,
    pwd_salt: Option<uuid::Uuid>,
    is_active: bool,
    is_deleted: bool,
) -> UserId {
    DbUser::insert(
        pool,
        NewDbUser {
            tenant_id: tenant,
            username: username,
            emails: &[],
            region: Region::Europe,
            trust_level: TrustLevel::User,
            flags: Flags(0),
            is_active,
            is_deleted,
            pwd_hash,
            pwd_salt,
        },
    )
    .await
    .expect("insert user")
}

// =============================================================
// Roles
// =============================================================

/// Роль с данным набором бит. Возвращает `role_id`.
pub async fn make_role(pool: &PgPool, tenant: TenantId, perms: PermMask) -> RoleId {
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
    perms: PermMask,
) -> RoleId {
    DbRole::insert(
        pool,
        NewDbRole {
            tenant_id: tenant,
            title: title.into(),
            description: None,
            perms,
            created_by: UserId::from_u128(0),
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
    role_perms: PermMask,
) -> RoleId {
    let role_id = make_role(pool, tenant, role_perms).await;
    attach_role(pool, tenant, user, role_id).await;
    role_id
}

/// Привязать существующую роль к юзеру.
pub async fn attach_role(pool: &PgPool, tenant: TenantId, user: UserId, role_id: RoleId) {
    DbUserRole::insert(
        pool,
        NewDbUserRole {
            tenant_id: tenant,
            user_id: user,
            role_id: role_id,
            created_by: UserId::from_u128(0),
        },
    )
    .await
    .expect("attach role");
}

/// Отвязать роль от юзера.
pub async fn detach_role(pool: &PgPool, tenant: TenantId, user: UserId, role_id: RoleId) {
    DbUserRole::delete_by_pk(pool, tenant, user, role_id)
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

use lib_auth::{CodeChallengeMethod, CodeVerifier, Prompt, RedirectUri, ResponseType, State};
use tower_cookies::Cookies;

use crate::oauth2::{AuthLevel, AuthStep, AuthorizeFirstParams, PackedAuthorizeState, StateSecret};

/// Пустой `Cookies` для тестов.
pub fn empty_cookies() -> Cookies {
    Cookies::default()
}

/// Собрать `PackedAuthorizeState` + tmp в cookie.
///
/// Возвращает `(packed, verifier)`. tmp в cookie — как в реальном flow,
/// `handle_continue` берёт его оттуда.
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

    let mut state = PackedAuthorizeState::new(params, tenant, &secret).unwrap();

    // сразу переводим в Ready или AwaitingConsent
    let step = if is_confirmed {
        AuthStep::Ready {
            auth_level: AuthLevel::Password,
        }
    } else {
        AuthStep::AwaitingConsent {
            auth_level: AuthLevel::Password,
        }
    };
    state.step = step;
    state.is_confirmed = is_confirmed;

    // tmp в cookie — как в реальном flow
    let tmp = svc
        .tokens
        .generate_tmp(Some(user_id), client, tenant)
        .unwrap();
    crate::web::cookie::set_tmp_token(cookies, tmp);

    (state.pack(svc.crypto()).unwrap(), verifier)
}

/// Собрать `Ctx` из tmp в cookie — для тестов `handle_continue`.
pub fn ctx_from_tmp(svc: &OAuth2Service, cookies: &Cookies) -> Option<crate::ctx::Ctx> {
    let c = crate::web::cookie::get_tmp_token(cookies)?;
    let p = svc.tokens.verify_tmp(c.value()).ok()?;
    Some(crate::ctx::Ctx::from_tmp_payload(&p))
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

/// Собрать `Ctx` для тестов (используется в `handle_authorize_first`).
pub fn ctx_for(user_id: UserId, client_id: ClientId, tenant: TenantId) -> crate::ctx::Ctx {
    crate::ctx::Ctx {
        kind: crate::ctx::CtxKind::Access,
        user_id: Some(user_id),
        client_id,
        session_id: Some(SessionId::now_v7()),
        attributes: attrs(tenant),
        perms: PermMask::from_bits(0b0001),
    }
}

/// Собрать полноценный `AppState` для интеграционных тестов.
pub async fn make_app_state(pool: PgPool) -> crate::state::AppState {
    let redis = make_redis().await;
    let ks = make_keystore().await;
    let crypto = StateCrypto::random();
    let tenants = TenantCache::new();
    let clients_cache = ClientsCache::default();

    crate::state::AppState::new(pool, redis, ks, crypto, tenants, clients_cache)
        .expect("AppState::new")
}
