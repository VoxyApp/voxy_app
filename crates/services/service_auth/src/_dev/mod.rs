use std::sync::Arc;

pub type Result<T> = core::result::Result<T, Error>;
pub type Error = Box<dyn std::error::Error>; // For early dev.

mod scylla_dev;

use lib_web::core::{
    db::{scylla::ConnectionParams, RedisClient, ScyllaClient},
    mm::ModelManager,
};
use tokio::sync::OnceCell;
use tracing::info;

/// Initialize environment for local development.
/// (for early development, will be called from main()).
pub async fn init_dev(keyspace: &str) {
    static INIT: OnceCell<()> = OnceCell::const_new();

    INIT.get_or_init(|| async {
        info!("{:<12} - init_dev_all()", "FOR-DEV-ONLY");

        scylla_dev::init_dev(keyspace).await.unwrap();
    })
    .await;
}

/// Initialize test environment.
pub async fn init_test() -> Arc<ModelManager> {
    static INIT: OnceCell<Arc<ModelManager>> = OnceCell::const_new();

    let mm = INIT
        .get_or_init(|| async {
            init_dev("dev").await;

            let redis = Arc::new(RedisClient::default().await.unwrap());

            let con_params = ConnectionParams {
                use_keyspace: Some("dev".into()),
                migrate: false,

                init_files: vec!["database/scylla/init_types.cql".into()],
                ..Default::default()
            };

            let scylla_client = Arc::new(ScyllaClient::connect(&con_params).await.unwrap());

            let mm = ModelManager::new()
                .with_redis(redis)
                .with_scylla(scylla_client);

            Arc::new(mm)
        })
        .await;

    mm.clone()
}
