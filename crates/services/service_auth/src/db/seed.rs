use crate::{Error, Result};
use lib_protocol::identifiers::{ClientId, IdUuid, TenantId};
use sqlx::PgPool;

#[cfg(feature = "dev")]
pub async fn seed_dev_db(pool: &PgPool) -> Result<()> {
    use lib_sqlx::AsDb;

    use crate::db::models::{
        client::{DbClient, DbClientDev},
        tenant::DbTenantDev,
    };

    let tenant_id = TenantId::new(111);
    let client_id = ClientId::from_u128(333);

    // clean db
    DbTenantDev::delete_by_pk(pool, tenant_id).await?;
    // DbClientDev::delete_by_pk(pool, tenant_id, id)

    // seed tenants
    DbTenantDev::insert(
        pool,
        DbTenantDev {
            id: tenant_id.as_db(),
            subdomain: "".to_string(),
            name: "voxy".to_string(),
            owner_id: None,
            is_deleted: false,
        },
    )
    .await?;

    // seed clients
    DbClientDev::insert(
        pool,
        DbClientDev {
            tenant_id: todo!(),
            id: todo!(),
            perms: todo!(),
            is_private: todo!(),
            require_consent: todo!(),
            is_active: todo!(),
            app_name: todo!(),
            description: todo!(),
            base_url: todo!(),
            website_url: todo!(),
            redirect_uris: todo!(),
            allowed_subdomains: todo!(),
            developer_id: todo!(),
            secret_hash: todo!(),
            secret_salt: todo!(),
            created_by: todo!(),
        },
    )
    .await?;

    // seed roles

    // seed users

    Ok(())
}
