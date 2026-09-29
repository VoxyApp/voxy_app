use super::*;

async fn issue_first_tokens(
    svc: &OAuth2Service,
    redis: &grapple_db::redis::Client,
    client: ClientId,
    user_id: UserId,
    tenant: TenantId,
    perms: PermMask,
) -> TokenResponse {
    let (code, verifier) = prepare_code(svc, redis, client, user_id, tenant, perms).await;
    svc.handle_authorization_code(&code, client, None, verifier, tenant)
        .await
        .unwrap()
}

#[sqlx::test]
async fn rotates(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b1011)).await;

    let svc = make_oauth2_service(pool, redis.clone()).await;
    let first = issue_first_tokens(
        &svc,
        &redis,
        client,
        user_id,
        tenant,
        PermMask::from_bits(0b1011),
    )
    .await;

    let second = svc
        .handle_refresh_token(&first.refresh_token, client, None, tenant)
        .await
        .unwrap();

    assert_ne!(first.refresh_token, second.refresh_token);
    assert_eq!(first.session_id, second.session_id);
    assert_eq!(first.perms, second.perms);
}

#[sqlx::test]
async fn replay_compromised(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b1011)).await;

    let svc = make_oauth2_service(pool, redis.clone()).await;
    let first = issue_first_tokens(
        &svc,
        &redis,
        client,
        user_id,
        tenant,
        PermMask::from_bits(0b1011),
    )
    .await;

    let _ = svc
        .handle_refresh_token(&first.refresh_token, client, None, tenant)
        .await
        .unwrap();

    let err = svc
        .handle_refresh_token(&first.refresh_token, client, None, tenant)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Session(SessionError::Compromised))
    ));
}

#[sqlx::test]
async fn picks_up_user_perms_change(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    let role_id = link_role(&pool, tenant, user_id, PermMask::from_bits(0b1011)).await;

    let svc = make_oauth2_service(pool.clone(), redis.clone()).await;
    let first = issue_first_tokens(
        &svc,
        &redis,
        client,
        user_id,
        tenant,
        PermMask::from_bits(0b1011),
    )
    .await;
    assert_eq!(first.perms.to_bits(), 0b1011);

    detach_role(&pool, tenant, user_id, role_id).await;

    let second = svc
        .handle_refresh_token(&first.refresh_token, client, None, tenant)
        .await
        .unwrap();

    assert_eq!(second.perms.to_bits(), 0);

    let session = svc
        .sessions
        .find_by_id(tenant, first.session_id)
        .await
        .unwrap();
    assert_eq!(PermMask::from_bytes(session.perms).to_bits(), 0);
}

#[sqlx::test]
async fn tenant_mismatch(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let ta = make_tenant(&pool, "a").await;
    let tb = make_tenant(&pool, "b").await;
    let client = make_client(&pool, ta).await;
    let user_id = make_user(&pool, ta).await;
    link_role(&pool, ta, user_id, PermMask::from_bits(0b1011)).await;

    let svc = make_oauth2_service(pool, redis.clone()).await;
    let first = issue_first_tokens(&svc, &redis, client, user_id, ta, PermMask::all()).await;

    let err = svc
        .handle_refresh_token(&first.refresh_token, client, None, tb)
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
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b1011)).await;

    let svc = make_oauth2_service(pool, redis.clone()).await;
    let first = issue_first_tokens(&svc, &redis, client_a, user_id, tenant, PermMask::all()).await;

    let err = svc
        .handle_refresh_token(&first.refresh_token, client_b, None, tenant)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Matching(
            MatchingError::ClientIdNotMatching
        ))
    ));
}
