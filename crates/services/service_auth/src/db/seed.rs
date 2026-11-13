use crate::Result;
use lib_protocol::identifiers::{ClientId, IdUuid, TenantId};
use sqlx::PgPool;

#[cfg(feature = "dev")]
pub async fn seed_dev_db(pool: &PgPool) -> Result<()> {
    if std::env::var("RESET_DB").is_err() {
        return Ok(());
    }

    use axum::body::Bytes;
    use grapple_pwd::ContentToHash;
    use lib_protocol::{
        Flags, PermMask, Region, TrustLevel,
        identifiers::{RoleId, UserId},
    };

    use tracing::debug;

    use crate::{
        db::models::{
            client::{DbClientDev, NewDbClientDev},
            role::{DbRoleDev, NewDbRoleDev},
            session::DbSession,
            tenant::{DbTenantDev, NewDbTenantDev},
            user::{DbUserDev, NewDbUserDev},
            user_roles::DbUserRoleIdDev,
        },
        state::Hashers,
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
    for session in DbSession::find_all_by_user_id(pool, tenant_id, Some(user_id)).await? {
        DbSession::delete_by_pk(pool, tenant_id, session.id()).await?;
    }
    DbTenantDev::delete_by_pk(pool, tenant_id).await?;

    // seed tenants
    debug!("seed tenants");
    DbTenantDev::insert(
        pool,
        NewDbTenantDev {
            id: tenant_id,
            subdomain: "",
            name: "voxy",
            owner_id: None,
            is_deleted: false,
        },
    )
    .await?;

    // seed clients
    debug!("seed clients");

    DbClientDev::insert(
        pool,
        NewDbClientDev {
            id: client_id,
            tenant_id,
            perms: PermMask::all(),
            is_private: false,
            require_consent: true,
            is_active: true,
            app_name: "Voxy App",
            description: None,
            base_url: Some("http://localhost:8002"),
            website_url: None,
            redirect_uris: &["http://localhost:8002/callback".to_string()],
            allowed_subdomains: &[],
            developer_id: Some(user_id),
            secret_hash: None,
            secret_salt: None,
            created_by: user_id,
        },
    )
    .await?;

    // seed roles
    debug!("seed roles");
    DbRoleDev::insert(
        pool,
        NewDbRoleDev {
            tenant_id: tenant_id,
            id: role_ids[0],
            title: "user",
            description: None,
            perms: PermMask::all(),
            created_by: user_id,
        },
    )
    .await?;
    DbRoleDev::insert(
        pool,
        NewDbRoleDev {
            tenant_id: tenant_id,
            id: role_ids[1],
            title: "admin",
            description: None,
            perms: PermMask::all(),
            created_by: user_id,
        },
    )
    .await?;

    // seed users
    debug!("seed users");
    let hashers = Hashers::from_config()?;
    let password = b"password1";
    let content = ContentToHash::with_random_salt(Bytes::copy_from_slice(password));
    let pwd_salt = content.salt;
    let pwd_hash = hashers.pwd.hash(content).await?;

    DbUserDev::insert(
        pool,
        NewDbUserDev {
            tenant_id: tenant_id,
            id: user_id,
            username: "grapple",
            emails: &["greenapple228882@gmail.com".to_string()],
            region: Region::Russia,
            trust_level: TrustLevel::User,
            flags: Flags(0),
            is_active: true,
            is_deleted: false,
            pwd_hash: Some(&pwd_hash),
            pwd_salt,
            deleted_by: None,
        },
    )
    .await?;

    // user roles
    debug!("seed user roles");
    for role in &role_ids {
        use crate::db::models::user_roles::NewDbUserRoleIdDev;

        DbUserRoleIdDev::insert(
            pool,
            NewDbUserRoleIdDev {
                tenant_id: tenant_id,
                user_id: user_id,
                role_id: *role,
                created_by: user_id,
            },
        )
        .await?;
    }

    Ok(())
}
