use axum::middleware;
use axum::response::IntoResponse;
use axum::{routing::get, Router};
use lib_web::auth::token::keystore::{KeyFile, KeyStore, KeyStoreConfig};
use lib_web::core::caching::moka::MokaCache;
use lib_web::core::caching::Cache;
use lib_web::core::db::scylla::ConnectionParams;
use lib_web::core::db::{RedisClient, ScyllaClient};
use lib_web::core::mm::ModelManager;
use lib_web::middleware::mw_auth::mw_ctx_resolver;
use lib_web::middleware::mw_req_stamp::mw_req_stamp_resolver;
use lib_web::middleware::mw_res_map::mw_response_map;
use lib_web::middleware::mw_tenant::tenant_middleware;
use lib_web::protocol::identifiers::KeyId;
use lib_web::routes::routes_static;
use lib_web::web_config;
use service_auth::consts::RECREATE;
use service_auth::services::{
    ClientService, OAuth2Service, RedisService, SessionService, TokenService, UserService,
};
use service_auth::state::AuthState;
use service_auth::{
    Result, _dev, crypt, health_check, init_clients, init_common_passwords, init_tenants, web,
};
use std::sync::Arc;
use tokio::net::TcpListener;
use tower_cookies::CookieManagerLayer;
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;
use tracing::info;
use tracing_subscriber::EnvFilter;

async fn home() -> impl IntoResponse {
    "Hello!!"
}

pub async fn init_keystore() -> Result<KeyStore> {
    let ks_config = KeyStoreConfig {
        keys: vec![
            (
                KeyId(service_auth::consts::ACCESS_TOKEN_KEY_ID),
                KeyFile::new()
                    .with_private_raw("keys/access_token.key")
                    .with_public_raw("keys/access_token.pub"),
            ),
            (
                KeyId(service_auth::consts::REFRESH_TOKEN_KEY_ID),
                KeyFile::new()
                    .with_private_raw("keys/refresh_token.key")
                    .with_public_raw("keys/refresh_token.pub"),
            ),
            (
                KeyId(service_auth::consts::ID_TOKEN_KEY_ID),
                KeyFile::new()
                    .with_private_raw("keys/id_token.key")
                    .with_public_raw("keys/id_token.pub"),
            ),
        ],
    };

    Ok(KeyStore::from_config(ks_config).await?)
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        // .without_time()
        .with_target(false)
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    // Init common passwords
    init_common_passwords().await?;

    crypt::init_crypto();

    // Init keys
    let ks = init_keystore().await?;
    let ks = Arc::new(ks);

    // TODO: FOR DEV ONLY
    if RECREATE {
        _dev::init_dev("auth").await;
    }

    let redis = RedisClient::default().await?;
    let redis = Arc::new(redis);

    let con_params = ConnectionParams {
        use_keyspace: Some("auth".into()),
        init_files: vec!["database/scylla/init_types.cql".into()],
        migrate: false,
        ..Default::default()
    };
    let scylla = ScyllaClient::connect(&con_params).await?;
    let scylla = Arc::new(scylla);

    let mm = ModelManager::new()
        .with_redis(redis)
        .with_scylla(scylla)
        .with_cache(Cache::Moka(Arc::new(MokaCache::new(10_000))));

    let mm = Arc::new(mm);

    // Создаем и загружаем tenant cache
    let tenants_cache = init_tenants(&mm).await?;

    // Создаем сервисы
    let user_service = UserService::new(mm.scylla_unwrap().clone());
    let client_service = ClientService::new(mm.scylla_unwrap().clone());
    let session_service = SessionService::new(mm.scylla_unwrap().clone());
    let token_service = TokenService::new(ks.clone());
    let redis_service = RedisService::new(mm.redis_unwrap().clone());
    let oauth2_service = OAuth2Service::new(
        user_service.clone(),
        client_service.clone(),
        session_service.clone(),
        token_service.clone(),
        redis_service.clone(),
    );

    let state = AuthState {
        mm: mm.clone(),
        ks: ks.clone(),
        tenants_cache: tenants_cache.clone(),
        user_service,
        client_service,
        session_service,
        token_service,
        redis_service,
        oauth2_service,
    };

    // -- Init allowed OAuth2 clients
    init_clients(&mm).await?;

    // -- Configure CORS
    let cors = CorsLayer::permissive();

    // -- Define Routes

    let oauth2_routes = web::oauth2::routes(state.clone());
    let service_routes = Router::new()
        .route("/callback", get(home))
        .route("/health", get(health_check))
        .with_state(state.clone());

    let routes_all = Router::new()
        .merge(service_routes)
        .merge(oauth2_routes)
        .layer(middleware::map_response(mw_response_map))
        .layer(middleware::from_fn_with_state(state, mw_ctx_resolver))
        .layer(middleware::from_fn_with_state(
            tenants_cache,
            tenant_middleware,
        ))
        .layer(CookieManagerLayer::new())
        .layer(middleware::from_fn(mw_req_stamp_resolver))
        .layer(cors)
        .layer(CompressionLayer::new())
        .fallback_service(routes_static::serve_dir(&web_config().WEB_FOLDER));

    // region:    --- Start Server

    let listener = TcpListener::bind("localhost:8001").await.unwrap();

    info!("{:<12} - {:?}\n", "LISTENING", listener.local_addr()?);

    axum::serve(listener, routes_all.into_make_service())
        .await
        .unwrap();

    // endregion: --- Start Server

    Ok(())
}
