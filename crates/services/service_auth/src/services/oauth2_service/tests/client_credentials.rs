use super::*;

#[sqlx::test]
async fn success(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;

    let secret: &[u8; 32] = b"0123456789abcdef0123456789abcdef";
    let (hash, salt) = hash_client_secret(secret).await;
    let client = make_private_client(&pool, tenant, &hash, salt).await;

    let svc = make_oauth2_service(pool, redis).await;
    let secret_typed = client_secret_from_bytes(secret);

    let resp = svc
        .handle_client_credentials(client, &secret_typed, tenant)
        .await
        .unwrap();

    assert!(!resp.access_token.is_empty());
    assert!(!resp.refresh_token.is_empty());
    assert_eq!(resp.perms.to_bits(), PermMask::all().to_bits());
}

#[sqlx::test]
async fn wrong_secret(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;

    let secret: &[u8; 32] = b"0123456789abcdef0123456789abcdef";
    let (hash, salt) = hash_client_secret(secret).await;
    let client = make_private_client(&pool, tenant, &hash, salt).await;

    let svc = make_oauth2_service(pool, redis).await;
    let wrong = ClientSecret::try_rand().unwrap();

    let err = svc
        .handle_client_credentials(client, &wrong, tenant)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Token(TokenError::ClientSecretNotSet))
    ));
}

#[sqlx::test]
async fn public_client_rejected(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;

    let svc = make_oauth2_service(pool, redis).await;
    let secret = ClientSecret::try_rand().unwrap();

    let err = svc
        .handle_client_credentials(client, &secret, tenant)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Token(TokenError::ClientNotPrivate))
    ));
}

#[sqlx::test]
async fn confidential_no_secret_hash(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client_full(
        &pool,
        tenant,
        PermMask::all(),
        true,
        false,
        &["https://example.com/cb".to_string()],
        None,
        None,
    )
    .await;

    let svc = make_oauth2_service(pool, redis).await;
    let secret = ClientSecret::try_rand().unwrap();

    let err = svc
        .handle_client_credentials(client, &secret, tenant)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Token(TokenError::ClientSecretNotSet))
    ));
}

#[sqlx::test]
async fn inactive_client(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;

    let secret: &[u8; 32] = b"0123456789abcdef0123456789abcdef";
    let (hash, salt) = hash_client_secret(secret).await;
    let client = make_private_client(&pool, tenant, &hash, salt).await;

    sqlx::query("UPDATE clients SET is_active = false WHERE tenant_id = $1 AND id = $2")
        .bind(tenant.as_db())
        .bind(client.as_db())
        .execute(&pool)
        .await
        .unwrap();

    let svc = make_oauth2_service(pool, redis).await;
    let secret_typed = client_secret_from_bytes(secret);

    let err = svc
        .handle_client_credentials(client, &secret_typed, tenant)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Token(TokenError::ClientDeactivated))
    ));
}
