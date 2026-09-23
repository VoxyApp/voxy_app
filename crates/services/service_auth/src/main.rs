use grapple_pwd::Hasher;
use grapple_utils::envs;
use lib_protocol::identifiers::{IdUuid, KeyId, TenantId, UserId};
use lib_protocol::{Flags, Region, TrustLevel, uuid};
use lib_sqlx::macros::Repo;
use lib_token::keystore::{KeyFile, KeyStore, KeyStoreConfig};
use service_auth::db::models::user::DbUserPartial;
use service_auth::db::models::{DbRole, DbTenant, DbUser};
use service_auth::state::{AppState, Hashers};
use service_auth::{Error, Result, db, domain, web};
use service_auth::{ServiceConfig, service_config};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::signal;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

async fn demo(pool: &PgPool) -> Result<()> {
    // ============================================
    // 0. Очистка перед тестом
    // ============================================
    tracing::info!("════════ CLEANUP ════════");

    // Удаляем всё, что ссылается на tenants/users/clients
    // Порядок: sessions → clients → users → roles → tenants
    // (дети — раньше родителей)
    sqlx::query!("DELETE FROM sessions").execute(pool).await?;
    sqlx::query!("DELETE FROM clients").execute(pool).await?;
    sqlx::query!("DELETE FROM users").execute(pool).await?;
    sqlx::query!("DELETE FROM roles").execute(pool).await?;
    sqlx::query!("DELETE FROM tenants WHERE id != 0")
        .execute(pool)
        .await?;

    let platform_tid = 0i64;
    let uid = UserId::from_u128(3).as_uuid();

    // ============================================
    // 1. Платформа (tenant_id = 0)
    // ============================================
    tracing::info!("════════ PLATFORM (tenant_id=0) ════════");

    // 1.1. Роли платформы
    DbRole::delete_by_pk(pool, platform_tid, "admin").await.ok();
    DbRole::delete_by_pk(pool, platform_tid, "user").await.ok();

    DbRole::insert(
        pool,
        &DbRole {
            tenant_id: platform_tid,
            title: "admin".to_string(),
            description: Some("Platform administrator".to_string()),
            perms: [0u8; 16],
            created_at: chrono::Utc::now(),
            created_by: uuid::Uuid::nil(),
            updated_at: None,
            updated_by: None,
        },
    )
    .await?;
    tracing::info!("✅ inserted platform role 'admin'");

    DbRole::insert(
        pool,
        &DbRole {
            tenant_id: platform_tid,
            title: "user".to_string(),
            description: Some("Platform user".to_string()),
            perms: [0u8; 16],
            created_at: chrono::Utc::now(),
            created_by: uuid::Uuid::nil(),
            updated_at: None,
            updated_by: None,
        },
    )
    .await?;
    tracing::info!("✅ inserted platform role 'user'");

    // find_by_pk с &str
    let platform_admin = DbRole::find_by_pk(pool, platform_tid, "admin")
        .await?
        .unwrap();
    tracing::info!("📋 find_by_pk('admin'): {:#?}", platform_admin);

    // find_all_in_scope / count_in_scope
    let platform_roles = DbRole::find_all_in_scope(pool, platform_tid).await?;
    for r in &platform_roles {
        tracing::info!("📋 platform role: {:#?}", r);
        tracing::info!("📋 platform role as domain: {:#?}", r.as_domain());
    }
    let n = DbRole::count_in_scope(pool, platform_tid).await?;
    tracing::info!("📊 platform roles count: {}", n);

    // exists_by_pk
    assert!(DbRole::exists_by_pk(pool, platform_tid, "admin").await?);
    assert!(!DbRole::exists_by_pk(pool, platform_tid, "nope").await?);

    // 1.2. Платформенный юзер
    DbUser::delete_by_pk(pool, platform_tid, uid).await.ok();

    DbUser::insert(
        pool,
        &DbUser {
            tenant_id: platform_tid,
            id: uid,
            username: "user1".to_string(),
            emails: vec![],
            pwd_hash: None,
            pwd_salt: None,
            roles: vec!["user".to_string()],
            region: Region::Europe as i16,
            trust_level: TrustLevel::User as i16,
            flags: Flags::EMAIL_VERIFIED.0 as i32,
            is_active: true,
            is_deleted: false,
            created_at: chrono::Utc::now(),
            updated_at: None,
            deleted_at: None,
            deleted_by: None,
        },
    )
    .await?;
    tracing::info!("✅ inserted platform user uid={}", uid);

    let platform_user = DbUser::find_by_pk(pool, platform_tid, uid)
        .await?
        .expect("platform user must exist");
    tracing::info!("📋 platform user: {:#?}", platform_user);

    // #[unique] username — со scope
    let by_name = DbUser::find_by_username(pool, platform_tid, "user1").await?;
    tracing::info!("📋 find_by_username: {:#?}", by_name);
    assert!(by_name.is_some());

    // #[index] region — со scope
    let eu_users = DbUser::find_all_by_region(pool, platform_tid, Region::Europe as i16).await?;
    tracing::info!("📊 find_all_by_region(Europe): {} users", eu_users.len());
    assert_eq!(eu_users.len(), 1);

    let asia_users = DbUser::find_all_by_region(pool, platform_tid, Region::Asia as i16).await?;
    assert!(asia_users.is_empty());

    tracing::info!("✅ platform ready");

    // ============================================
    // 2. Новый тенант
    // ============================================
    tracing::info!("════════ TENANT ════════");

    let tenant_id = 1i64;
    DbTenant::delete_by_pk(pool, tenant_id).await.ok();

    DbTenant::insert(
        pool,
        &DbTenant {
            id: tenant_id,
            subdomain: "acme".to_string(),
            name: "Acme Corp".to_string(),
            owner_id: Some(uid),
            is_deleted: false,
            created_at: chrono::Utc::now(),
            updated_at: None,
        },
    )
    .await?;
    tracing::info!("✅ inserted tenant id={}", tenant_id);

    let tenant = DbTenant::find_by_pk(pool, tenant_id)
        .await?
        .expect("tenant must exist");
    tracing::info!("📋 tenant: {:#?}", tenant);

    // #[unique] subdomain — БЕЗ scope (простой PK)
    let by_sub = DbTenant::find_by_subdomain(pool, "acme").await?;
    tracing::info!("📋 find_by_subdomain('acme'): {:#?}", by_sub);
    assert!(by_sub.is_some());

    let missing = DbTenant::find_by_subdomain(pool, "nonexistent").await?;
    assert!(missing.is_none());

    // ============================================
    // 3. Роли нового тенанта
    // ============================================
    DbRole::delete_by_pk(pool, tenant_id, "admin").await.ok();
    DbRole::delete_by_pk(pool, tenant_id, "user").await.ok();

    DbRole::insert(
        pool,
        &DbRole {
            tenant_id,
            title: "admin".to_string(),
            description: Some("Tenant administrator".to_string()),
            perms: [0u8; 16],
            created_at: chrono::Utc::now(),
            created_by: uid,
            updated_at: None,
            updated_by: None,
        },
    )
    .await?;
    tracing::info!("✅ inserted tenant role 'admin'");

    DbRole::insert(
        pool,
        &DbRole {
            tenant_id,
            title: "user".to_string(),
            description: Some("Tenant user".to_string()),
            perms: [0u8; 16],
            created_at: chrono::Utc::now(),
            created_by: uid,
            updated_at: None,
            updated_by: None,
        },
    )
    .await?;
    tracing::info!("✅ inserted tenant role 'user'");

    let tenant_roles = DbRole::find_all_in_scope(pool, tenant_id).await?;
    for r in &tenant_roles {
        tracing::info!("📋 tenant role: {:#?}", r);
    }

    // ============================================
    // 4. Юзер нового тенанта — тот же uid, другой tid
    // ============================================
    DbUser::insert(
        pool,
        &DbUser {
            tenant_id,
            id: uid,
            username: "user1".to_string(),
            emails: vec![],
            pwd_hash: None,
            pwd_salt: None,
            roles: vec!["user".to_string()],
            region: Region::Europe as i16,
            trust_level: TrustLevel::User as i16,
            flags: Flags::EMAIL_VERIFIED.0 as i32,
            is_active: true,
            is_deleted: false,
            created_at: chrono::Utc::now(),
            updated_at: None,
            deleted_at: None,
            deleted_by: None,
        },
    )
    .await?;
    tracing::info!("✅ inserted tenant user uid={}", uid);

    let tenant_user = DbUser::find_by_pk(pool, tenant_id, uid)
        .await?
        .expect("tenant user must exist");
    tracing::info!("📋 tenant user: {:#?}", tenant_user);

    // ============================================
    // 5. Проверка: один uid, два тенанта
    // ============================================
    tracing::info!("════════ CROSS-CHECKS ════════");

    assert!(
        platform_user.tenant_id != tenant_user.tenant_id,
        "different tenants"
    );
    assert_eq!(platform_user.id, tenant_user.id, "same uid");
    assert_eq!(
        platform_user.username, tenant_user.username,
        "same username"
    );
    tracing::info!("✅ same uid, different tenants");

    // #[unique] username — изоляция по тенанту
    let u0 = DbUser::find_by_username(pool, platform_tid, "user1").await?;
    let u1 = DbUser::find_by_username(pool, tenant_id, "user1").await?;
    assert!(u0.is_some());
    assert!(u1.is_some());
    assert_ne!(u0.unwrap().tenant_id, u1.unwrap().tenant_id);
    tracing::info!("✅ find_by_username isolated by tenant");

    let tenant_admin = DbRole::find_by_pk(pool, tenant_id, "admin").await?.unwrap();

    assert_eq!(platform_admin.title, tenant_admin.title, "same title");
    assert_ne!(
        platform_admin.tenant_id, tenant_admin.tenant_id,
        "different tenant"
    );
    assert_ne!(
        platform_admin.description, tenant_admin.description,
        "different description"
    );
    tracing::info!("✅ same role title, different tenants");

    let platform_users_count = DbUser::count_in_scope(pool, platform_tid).await?;
    let tenant_users_count = DbUser::count_in_scope(pool, tenant_id).await?;
    tracing::info!(
        "📊 platform users: {}, tenant users: {}",
        platform_users_count,
        tenant_users_count
    );

    let platform_roles_count = DbRole::count_in_scope(pool, platform_tid).await?;
    let tenant_roles_count = DbRole::count_in_scope(pool, tenant_id).await?;
    tracing::info!(
        "📊 platform roles: {}, tenant roles: {}",
        platform_roles_count,
        tenant_roles_count
    );

    // ============================================
    // 6. UPDATE и повторное чтение
    // ============================================
    tracing::info!("════════ UPDATE + RE-READ ════════");

    // 6.1. Обновляем username платформенного юзера
    let mut user = platform_user.clone();
    user.username = "user1_renamed".to_string();
    DbUser::update(pool, &user).await?;
    tracing::info!("✅ updated platform user username");

    let updated_user = DbUser::find_by_pk(pool, platform_tid, uid)
        .await?
        .expect("user must exist");
    tracing::info!("📋 platform user after update: {:#?}", updated_user);
    assert_eq!(updated_user.username, "user1_renamed");

    // 6.2. Обновляем описание платформенной роли admin
    let mut role = platform_admin.clone();
    role.description = Some("Platform super admin".to_string());
    DbRole::update(pool, &role).await?;
    tracing::info!("✅ updated platform role 'admin'");

    let updated_role = DbRole::find_by_pk(pool, platform_tid, "admin")
        .await?
        .expect("role must exist");
    tracing::info!("📋 platform role after update: {:#?}", updated_role);
    assert_eq!(
        updated_role.description.as_deref(),
        Some("Platform super admin")
    );

    // 6.3. Обновляем имя тенанта
    let mut t = tenant.clone();
    t.name = "Acme Corporation".to_string();
    DbTenant::update(pool, &t).await?;
    tracing::info!("✅ updated tenant name");

    let updated_tenant = DbTenant::find_by_pk(pool, tenant_id)
        .await?
        .expect("tenant must exist");
    tracing::info!("📋 tenant after update: {:#?}", updated_tenant);
    assert_eq!(updated_tenant.name, "Acme Corporation");

    // ============================================
    // 7. Partial-проекция
    // ============================================
    tracing::info!("════════ PARTIAL ════════");

    let mut pu = DbUserPartial::find_by_pk(pool, tenant_id, uid)
        .await?
        .expect("partial must exist");
    tracing::info!("📋 tenant user partial: {:#?}", pu);

    pu.username = "user1_via_partial".to_string();
    DbUserPartial::update(pool, &pu).await?;
    tracing::info!("✅ partial update ok");

    let pu = DbUserPartial::find_by_pk(pool, tenant_id, uid)
        .await?
        .expect("partial must exist");
    tracing::info!("📋 partial after update: {:#?}", pu);
    assert_eq!(pu.username, "user1_via_partial");

    let u = DbUser::find_by_pk(pool, tenant_id, uid)
        .await?
        .expect("user must exist");
    assert_eq!(u.username, "user1_via_partial");
    tracing::info!("✅ full user reflects partial update");

    // ============================================
    // 8. exists
    // ============================================
    tracing::info!("════════ EXISTS ════════");

    let exists_platform = DbUser::exists_by_pk(pool, platform_tid, uid).await?;
    let exists_tenant = DbUser::exists_by_pk(pool, tenant_id, uid).await?;
    let exists_nowhere = DbUser::exists_by_pk(pool, 999, uid).await?;

    tracing::info!("📊 exists(platform, uid): {}", exists_platform);
    tracing::info!("📊 exists(tenant, uid): {}", exists_tenant);
    tracing::info!("📊 exists(999, uid): {}", exists_nowhere);

    assert!(exists_platform);
    assert!(exists_tenant);
    assert!(!exists_nowhere);

    tracing::info!("✅ demo done");

    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();

    let config = service_config();
    tracing::info!("configuration loaded: {:#?}", config);

    let pool = db::build_pool(&config).await?;

    // ⚠️  Optional dev reset. Drops everything if RESET_DB is set.
    db::reset::reset_if_requested(&pool).await?;

    db::run_migrations(&pool).await?;

    demo(&pool).await?;
    return Ok(());

    if std::env::var("RUN_DB_BENCH").is_ok() {
        // db::bench::run(&pool).await?;
        return Ok(());
    }

    let ks = Arc::new(init_keystore().await?);
    tracing::info!("🔑 KeyStore ready");

    // services::client_service::test_flow(&pool).await?;

    let hashers = Hashers::from_config()?;
    hashers.log();

    let state = AppState::new(pool, hashers);
    let app = web::build_router(state);

    let listener = TcpListener::bind(&config.BIND_ADDRESS).await?;
    tracing::info!("🚀 listening on {}", listener.local_addr()?);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("👋 shutdown complete");

    Ok(())
}

pub async fn init_keystore() -> Result<KeyStore> {
    let ks_config = KeyStoreConfig {
        keys: vec![
            (
                service_auth::consts::key_id::ACCESS,
                KeyFile::new()
                    .with_private_raw("keys/access_token.key")
                    .with_public_raw("keys/access_token.pub"),
            ),
            (
                service_auth::consts::key_id::REFRESH,
                KeyFile::new()
                    .with_private_raw("keys/refresh_token.key")
                    .with_public_raw("keys/refresh_token.pub"),
            ),
            (
                service_auth::consts::key_id::ID,
                KeyFile::new()
                    .with_private_raw("keys/id_token.key")
                    .with_public_raw("keys/id_token.pub"),
            ),
            (
                service_auth::consts::key_id::TMP,
                KeyFile::new()
                    .with_private_raw("keys/tmp_token.key")
                    .with_public_raw("keys/tmp_token.pub"),
            ),
        ],
    };

    Ok(KeyStore::from_config(ks_config).await?)
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new("service_auth=debug,lib_token=debug,lib_protocol=debug,sqlx=warn")
    });

    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_target(true))
        .init();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => tracing::info!("received Ctrl+C"),
        _ = terminate => tracing::info!("received SIGTERM"),
    }

    tokio::time::sleep(Duration::from_millis(50)).await;
}
