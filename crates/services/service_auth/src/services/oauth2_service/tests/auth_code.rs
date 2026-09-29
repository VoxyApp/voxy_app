use super::*;

#[sqlx::test]
async fn success(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b1011)).await;

    let svc = make_oauth2_service(pool, redis.clone()).await;
    let (code, verifier) = prepare_code(
        &svc,
        &redis,
        client,
        user_id,
        tenant,
        PermMask::from_bits(0b1011),
    )
    .await;

    let resp = svc
        .handle_authorization_code(&code, client, None, verifier, tenant)
        .await
        .unwrap();

    assert_eq!(resp.perms, PermMask::from_bits(0b1011));
    assert!(!resp.access_token.is_empty());
    assert!(!resp.refresh_token.is_empty());
}

#[sqlx::test]
async fn invalid_unpack(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;

    let svc = make_oauth2_service(pool, redis).await;
    let verifier = CodeVerifier::try_rand().unwrap();

    let err = svc
        .handle_authorization_code("garbage-not-base64", client, None, verifier, tenant)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Token(TokenError::InvalidCode))
    ));
}

#[sqlx::test]
async fn tenant_mismatch(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let ta = make_tenant(&pool, "a").await;
    let tb = make_tenant(&pool, "b").await;
    let client = make_client(&pool, ta).await;
    let user_id = make_user(&pool, ta).await;

    let svc = make_oauth2_service(pool, redis.clone()).await;
    let (code, verifier) = prepare_code(&svc, &redis, client, user_id, ta, PermMask::all()).await;

    let err = svc
        .handle_authorization_code(&code, client, None, verifier, tb)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Matching(
            MatchingError::TenantIdNotMatching
        ))
    ));
}

#[sqlx::test]
async fn client_mismatch(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client_a = make_client(&pool, tenant).await;
    let client_b = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;

    let svc = make_oauth2_service(pool, redis.clone()).await;
    let (code, verifier) =
        prepare_code(&svc, &redis, client_a, user_id, tenant, PermMask::all()).await;

    let err = svc
        .handle_authorization_code(&code, client_b, None, verifier, tenant)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Matching(
            MatchingError::ClientIdNotMatching
        ))
    ));
}

#[sqlx::test]
async fn already_used(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b1011)).await;

    let svc = make_oauth2_service(pool, redis.clone()).await;
    let (code, verifier) =
        prepare_code(&svc, &redis, client, user_id, tenant, PermMask::all()).await;

    let _ = svc
        .handle_authorization_code(&code, client, None, verifier.clone(), tenant)
        .await
        .unwrap();

    let err = svc
        .handle_authorization_code(&code, client, None, verifier, tenant)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Token(TokenError::CodeExpired))
    ));
}

#[sqlx::test]
async fn bad_pkce(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b1011)).await;

    let svc = make_oauth2_service(pool, redis.clone()).await;
    let (code, _) = prepare_code(&svc, &redis, client, user_id, tenant, PermMask::all()).await;

    let wrong = CodeVerifier::try_rand().unwrap();
    let err = svc
        .handle_authorization_code(&code, client, None, wrong, tenant)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Token(TokenError::InvalidVerifier))
    ));
}

#[sqlx::test]
async fn perms_intersected_with_user(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis.clone()).await;
    let (code, verifier) = prepare_code(
        &svc,
        &redis,
        client,
        user_id,
        tenant,
        PermMask::from_bits(0b1111),
    )
    .await;

    let resp = svc
        .handle_authorization_code(&code, client, None, verifier, tenant)
        .await
        .unwrap();

    assert_eq!(resp.perms.to_bits(), 0b0001);
}

#[sqlx::test]
async fn perms_intersected_with_client(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client_with_perms(&pool, tenant, PermMask::from_bits(0b0011)).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b1111)).await;

    let svc = make_oauth2_service(pool, redis.clone()).await;
    let (code, verifier) = prepare_code(
        &svc,
        &redis,
        client,
        user_id,
        tenant,
        PermMask::from_bits(0b1111),
    )
    .await;

    let resp = svc
        .handle_authorization_code(&code, client, None, verifier, tenant)
        .await
        .unwrap();

    assert_eq!(resp.perms.to_bits(), 0b0011);
}

#[sqlx::test]
async fn user_deactivated(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool.clone(), redis.clone()).await;
    let (code, verifier) =
        prepare_code(&svc, &redis, client, user_id, tenant, PermMask::all()).await;

    sqlx::query("UPDATE users SET is_active = false WHERE tenant_id = $1 AND id = $2")
        .bind(tenant.as_db())
        .bind(user_id.as_db())
        .execute(&pool)
        .await
        .unwrap();

    let err = svc
        .handle_authorization_code(&code, client, None, verifier, tenant)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Login(
            lib_auth::errors::LoginError::UserDeactivated
        ))
    ));
}
