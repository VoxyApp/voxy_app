use std::{collections::HashSet, sync::Arc};

use futures::join;
use lib_web::{
    auth::ClientSecret,
    core::db::{scylla::ConnectionParams, ScyllaClient},
    protocol::{
        identifiers::{ClientId, IdUuid, TenantId, UserId},
        PermMask, Random,
    },
};
use tracing::debug;

use super::Result;
use crate::{
    models::auth::{client_info::ClientInfo, role::Role, user::UserForLogin},
    service_config,
};

pub async fn init_dev(keyspace: &str) -> Result<()> {
    debug!("{:<12} - DEV ONLY", "INIT DEV SCYLLA DB");

    let con_params = ConnectionParams {
        use_keyspace: Some(keyspace.into()),
        recreate_keyspace: true,
        migrate: true,

        init_files: vec!["database/scylla/init_types.cql".into()],

        ..Default::default()
    };
    let client = Arc::new(ScyllaClient::connect(&con_params).await?);

    // Run im parallel
    let (role_result, client_result, user_result) = join!(
        seed_roles(&client),
        seed_clients(&client),
        seed_users(&client),
    );

    // Errors check
    role_result?;
    client_result?;
    user_result?;

    Ok(())
}

// region:    --- SEED METHODS

async fn create_voxy_client() -> Result<ClientInfo> {
    let mut voxy_client = ClientInfo::new(ClientId::from_u128(333), "Voxy Test");
    voxy_client.redirection_uris = HashSet::from([
        "voxy://callback".into(),
        "http://localhost:8001/callback".into(),
    ]);
    voxy_client.is_active = true;
    voxy_client.is_private = true;
    voxy_client.require_consent = true;
    voxy_client.perms = PermMask::all().as_uuid();

    let client_secret = ClientSecret::rand();
    voxy_client.update_secret(&client_secret).await?;

    Ok(voxy_client)
}

async fn create_auth_client() -> Result<ClientInfo> {
    let mut auth_client = ClientInfo::new(
        ClientId::from_uuid(service_config().ISSUER_UUID),
        "Voxy Auth",
    );
    auth_client.redirection_uris = HashSet::from([
        "voxy://callback".into(),
        "http://localhost:8001/callback".into(),
    ]);
    auth_client.is_active = true;
    auth_client.is_private = true;
    auth_client.require_consent = false;

    let client_secret = ClientSecret::rand();
    auth_client.update_secret(&client_secret).await?;

    Ok(auth_client)
}

async fn seed_clients(scylla: &ScyllaClient) -> Result<()> {
    debug!("{:<12} - DEV ONLY", "SEED CLIENTS");

    let voxy_client = create_voxy_client().await?;
    let auth_client = create_auth_client().await?;

    scylla.insert_many(&[voxy_client, auth_client], 3).await?;

    Ok(())
}

async fn seed_roles(scylla: &ScyllaClient) -> Result<()> {
    debug!("{:<12} - DEV ONLY", "SEED ROLES");

    let mut user_role = Role::new("user");
    let perm_mask = PermMask::all();

    // let mut auth_view = perm_mask.auth_view();
    // auth_view.set_login();
    // auth_view.set_change_password();
    // auth_view.set_view_sessions();
    // auth_view.set_terminate_all_sessions();
    // auth_view.set_refresh_token();
    // auth_view.set_change_password();

    user_role.perms = perm_mask.as_uuid();

    scylla.insert_many(&[user_role], 3).await?;

    Ok(())
}

async fn seed_users(scylla: &ScyllaClient) -> Result<()> {
    debug!("{:<12} - DEV ONLY", "SEED USERS");

    let mut user = UserForLogin::new("grapple", TenantId::SERVICE);
    user.id = UserId::from_u128(666);
    user.roles.insert("user".into());
    user.update_password(b"password1").await?;

    scylla.insert_many(&[user], 3).await?;

    Ok(())
}

// endregion: --- SEED METHODS
