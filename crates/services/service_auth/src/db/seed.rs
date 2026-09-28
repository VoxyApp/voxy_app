use crate::{Error, Result};
use lib_protocol::identifiers::{ClientId, IdUuid, TenantId};
use sqlx::PgPool;

#[cfg(feature = "dev")]
pub async fn seed_dev_db(pool: &PgPool) -> Result<()> {
    use lib_protocol::{
        Flags, PermMask, Region, TrustLevel,
        identifiers::{RoleId, UserId},
    };
    use lib_sqlx::AsDb;
    use tracing::debug;

    use crate::db::models::{
        client::{DbClient, DbClientDev},
        role::DbRoleDev,
        tenant::DbTenantDev,
        user::DbUserDev,
        user_roles::DbUserRoleIdDev,
    };

    let tenant_id = TenantId::SERVICE;
    let client_id = ClientId::from_u128(333);
    let user_id = UserId::from_u128(444);
    let role_ids = vec![RoleId::from_u128(111), RoleId::from_u128(222)];

    // clean db
    debug!("cleaning db");
    DbClientDev::delete_by_pk(pool, tenant_id, client_id).await?;
    for role in &role_ids {
        DbRoleDev::delete_by_pk(pool, tenant_id, *role).await?;
    }
    DbUserDev::delete_by_pk(pool, tenant_id, user_id).await?;
    DbTenantDev::delete_by_pk(pool, tenant_id).await?;

    // seed tenants
    debug!("seed tenants");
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
    debug!("seed clients");
    let client = DbClientDev {
        tenant_id: tenant_id.as_db(),
        id: client_id.as_db(),
        perms: PermMask::all().as_db(),
        is_private: false,
        require_consent: true,
        is_active: true,
        app_name: "Voxy App".to_string(),
        description: None,
        base_url: Some("http://localhost:8002".to_string()),
        website_url: None,
        redirect_uris: vec!["http://localhost:8002/callback".to_string()],
        allowed_subdomains: vec![],
        developer_id: Some(user_id.as_db()),
        secret_hash: None,
        secret_salt: None,
        created_by: user_id.as_db(),
    };

    DbClientDev::insert(pool, client).await?;

    // seed roles
    debug!("seed roles");
    DbRoleDev::insert(
        pool,
        DbRoleDev {
            tenant_id: tenant_id.as_db(),
            id: role_ids[0].as_db(),
            title: "user".to_string(),
            description: None,
            perms: PermMask::all().as_db(),
            created_by: user_id.as_db(),
        },
    )
    .await?;
    DbRoleDev::insert(
        pool,
        DbRoleDev {
            tenant_id: tenant_id.as_db(),
            id: role_ids[1].as_db(),
            title: "admin".to_string(),
            description: None,
            perms: PermMask::all().as_db(),
            created_by: user_id.as_db(),
        },
    )
    .await?;

    // seed users
    debug!("seed users");
    DbUserDev::insert(
        pool,
        DbUserDev {
            tenant_id: tenant_id.as_db(),
            id: user_id.as_db(),
            username: "grapple".to_string(),
            emails: vec!["greenapple228882@gmail.com".to_string()],
            region: Region::Russia.as_db(),
            trust_level: TrustLevel::User.as_db(),
            flags: Flags(0).as_db(),
            is_active: true,
            is_deleted: false,
            pwd_hash: None,
            pwd_salt: None,
            deleted_by: None,
        },
    )
    .await?;

    // user roles
    debug!("seed user roles");
    for role in &role_ids {
        DbUserRoleIdDev::insert(
            pool,
            DbUserRoleIdDev {
                tenant_id: tenant_id.as_db(),
                user_id: user_id.as_db(),
                role_id: role.as_db(),
                created_by: user_id.as_db(),
            },
        )
        .await?;
    }

    Ok(())
}
