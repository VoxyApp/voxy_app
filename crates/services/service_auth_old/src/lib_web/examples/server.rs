use axum::response::IntoResponse;
use axum::routing::post;
use axum::Router;
use axum::{middleware, Json};
use lib_protocol::identifiers::ClientId;
use lib_web::auth::token::keystore::{KeyStore, KeyStoreConfig};
use lib_web::core::caching::moka::MokaCache;
use lib_web::core::caching::Cache;
use lib_web::core::db::RedisClient;
use lib_web::core::mm::ModelManager;
use lib_web::middleware::mw_auth::{mw_ctx_resolver, CtxW};
use lib_web::middleware::mw_req_stamp::mw_req_stamp_resolver;
use lib_web::middleware::mw_res_map::mw_response_map;
use lib_web::oauth2::tenants::TenantCache;
use lib_web::routes::routes_static;
use lib_web::state::BaseState;
use lib_web::web_config;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::net::TcpListener;
use tower_cookies::CookieManagerLayer;
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;
use tracing::info;
use tracing_subscriber::EnvFilter;

pub type Result<T> = core::result::Result<T, Error>;
pub type Error = Box<dyn std::error::Error>;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .without_time()
        .with_target(false)
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    // Init tenants
    let by_subdomain = HashMap::from([]);
    let by_id = HashMap::from([]);

    let tenants = TenantCache::from(by_subdomain, by_id);

    // Init keys
    let ks_config = KeyStoreConfig { keys: vec![] };
    let ks = KeyStore::from_config(ks_config).await?;
    let ks = Arc::new(ks);

    // Init mm
    let redis = Arc::new(RedisClient::default().await?);
    let cache = Arc::new(MokaCache::new(300));

    let mm = ModelManager::new()
        .with_redis(redis)
        .with_cache(Cache::Moka(cache));
    let mm = Arc::new(mm);

    let state = BaseState::new(mm.clone(), ks.clone(), tenants);

    // -- Init allowed OAuth2 clients
    // init_clients(&mm.clone(), Some(&[lib_web::consts::TMP_TOKEN_AUD])).await?;

    // -- Configure CORS
    let cors = CorsLayer::permissive();

    // -- Define Routes
    let routes = routes(mm.clone());

    let routes_all = Router::new()
        .merge(routes)
        .layer(middleware::map_response(mw_response_map))
        .layer(middleware::from_fn_with_state(state, mw_ctx_resolver))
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

pub fn routes(mm: Arc<ModelManager>) -> Router {
    Router::new()
        .route("/api/tst", post(post_tst_handler))
        .with_state(mm)
}

#[derive(serde::Serialize)]
struct Resp {
    client_id: ClientId,
}

async fn post_tst_handler(
    CtxW(ctx): CtxW,
    // State(mm): State<Arc<ModelManager>>,
) -> lib_web::Result<impl IntoResponse> {
    // Logic here

    tracing::debug!("{ctx:#?}");

    let client_id = ctx.client_id();

    let resp = Resp { client_id };

    Ok(Json(resp))
}
