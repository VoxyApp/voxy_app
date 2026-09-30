use super::*;

// =============================================================
// Обычные flow
// =============================================================

#[sqlx::test]
async fn invalid_packed(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let _client = make_client(&pool, tenant).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let err = svc
        .handle_continue("not-a-valid-packed", tenant, None, &cookies)
        .await
        .unwrap_err();

    assert!(matches!(err, crate::Error::Crypto(_)));
}

#[sqlx::test]
async fn missing_cookie(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies_with_secret = empty_cookies();

    let (packed, _verifier) = make_packed_authorize_state(
        &svc,
        &cookies_with_secret,
        tenant,
        client,
        user_id,
        Prompt::Submit,
        false,
    );

    // cookies без auth_secret, но с tmp — их и передаём
    let cookies_empty = empty_cookies();
    let err = svc
        .handle_continue(&packed, tenant, None, &cookies_empty)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Format(
            lib_auth::errors::FormatError::MissingAuthSecret
        ))
    ));
}

#[sqlx::test]
async fn tenant_mismatch(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let ta = make_tenant(&pool, "a").await;
    let tb = make_tenant(&pool, "b").await;
    let client = make_client(&pool, ta).await;
    let user_id = make_user(&pool, ta).await;
    link_role(&pool, ta, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let (packed, _verifier) =
        make_packed_authorize_state(&svc, &cookies, ta, client, user_id, Prompt::Submit, false);
    let ctx = ctx_from_tmp(&svc, &cookies).unwrap();

    let err = svc
        .handle_continue(&packed, tb, Some(ctx), &cookies)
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
async fn require_consent_redirects_to_confirm(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client_full(
        &pool,
        tenant,
        PermMask::all(),
        false,
        true,
        &["https://example.com/cb".to_string()],
        None,
        None,
    )
    .await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let (packed, _verifier) = make_packed_authorize_state(
        &svc,
        &cookies,
        tenant,
        client,
        user_id,
        Prompt::Submit,
        false,
    );
    let ctx = ctx_from_tmp(&svc, &cookies).unwrap();

    let outcome = svc
        .handle_continue(&packed, tenant, Some(ctx), &cookies)
        .await
        .unwrap();
    assert!(matches!(outcome, ContinueOutcome::RedirectToConfirm { .. }));
}

#[sqlx::test]
async fn no_consent_required_issues_code(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let (packed, _verifier) = make_packed_authorize_state(
        &svc,
        &cookies,
        tenant,
        client,
        user_id,
        Prompt::Submit,
        false,
    );
    let ctx = ctx_from_tmp(&svc, &cookies).unwrap();

    let outcome = svc
        .handle_continue(&packed, tenant, Some(ctx), &cookies)
        .await
        .unwrap();
    match outcome {
        ContinueOutcome::RedirectToClient { code, state, .. } => {
            assert!(!code.is_empty());
            assert!(!state.is_empty());
        }
        _ => panic!("expected RedirectToClient"),
    }
}

#[sqlx::test]
async fn confirmed_with_require_consent_issues_code(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client_full(
        &pool,
        tenant,
        PermMask::all(),
        false,
        true,
        &["https://example.com/cb".to_string()],
        None,
        None,
    )
    .await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let (packed, _verifier) = make_packed_authorize_state(
        &svc,
        &cookies,
        tenant,
        client,
        user_id,
        Prompt::Submit,
        true,
    );
    let ctx = ctx_from_tmp(&svc, &cookies).unwrap();

    let outcome = svc
        .handle_continue(&packed, tenant, Some(ctx), &cookies)
        .await
        .unwrap();
    assert!(matches!(outcome, ContinueOutcome::RedirectToClient { .. }));
}

#[sqlx::test]
async fn issues_one_shot_code(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool.clone(), redis.clone()).await;
    let cookies = empty_cookies();

    let (packed, verifier) = make_packed_authorize_state(
        &svc,
        &cookies,
        tenant,
        client,
        user_id,
        Prompt::Submit,
        false,
    );
    let ctx = ctx_from_tmp(&svc, &cookies).unwrap();

    let outcome = svc
        .handle_continue(&packed, tenant, Some(ctx), &cookies)
        .await
        .unwrap();
    let code = match outcome {
        ContinueOutcome::RedirectToClient { code, .. } => code,
        _ => panic!("expected RedirectToClient"),
    };

    // Первый обмен — успех
    let _ = svc
        .handle_authorization_code(&code, client, None, verifier.clone(), tenant)
        .await
        .unwrap();

    // Второй обмен — code уже использован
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
async fn prompt_none_no_consent_issues_code(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let (packed, _verifier) =
        make_packed_authorize_state(&svc, &cookies, tenant, client, user_id, Prompt::None, false);
    let ctx = ctx_from_tmp(&svc, &cookies).unwrap();

    let outcome = svc
        .handle_continue(&packed, tenant, Some(ctx), &cookies)
        .await
        .unwrap();
    assert!(matches!(outcome, ContinueOutcome::RedirectToClient { .. }));
}

// =============================================================
// prompt=none → OIDC error redirect
// =============================================================

#[sqlx::test]
async fn prompt_none_require_consent_redirects_to_client_error(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client_full(
        &pool,
        tenant,
        PermMask::all(),
        false,
        true,
        &["https://example.com/cb".to_string()],
        None,
        None,
    )
    .await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let (packed, _verifier) =
        make_packed_authorize_state(&svc, &cookies, tenant, client, user_id, Prompt::None, false);
    let ctx = ctx_from_tmp(&svc, &cookies).unwrap();

    let outcome = svc
        .handle_continue(&packed, tenant, Some(ctx), &cookies)
        .await
        .unwrap();

    match outcome {
        ContinueOutcome::RedirectToClientError(err) => {
            assert_eq!(err.error, "consent_required");
            let url = err.to_url().unwrap();
            assert!(url.contains("error=consent_required"), "url = {url}");
            assert!(url.contains("state="), "url = {url}");
        }
        other => panic!("expected RedirectToClientError, got {other:?}"),
    }
}

#[sqlx::test]
async fn prompt_none_no_user_redirects_to_client_error(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    // state без user — собираем вручную (без tmp в cookie)
    let packed = make_state_no_user(&cookies, &svc, tenant, client, Prompt::None);

    // tmp нет — ctx = None
    let outcome = svc
        .handle_continue(&packed, tenant, None, &cookies)
        .await
        .unwrap();

    match outcome {
        ContinueOutcome::RedirectToClientError(err) => {
            assert_eq!(err.error, "login_required");
        }
        other => panic!("expected RedirectToClientError, got {other:?}"),
    }
}

// =============================================================
// prompt=none: security-инварианты (ошибки до prompt-ветки)
// =============================================================

#[sqlx::test]
async fn prompt_none_expired_state_returns_error(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let (packed, _verifier) =
        make_packed_authorize_state(&svc, &cookies, tenant, client, user_id, Prompt::None, false);
    let ctx = ctx_from_tmp(&svc, &cookies).unwrap();

    // Распакуем, сломаем exp, запакуем обратно.
    let mut state = PackedAuthorizeState::unpack(&packed, svc.crypto()).unwrap();
    state.exp = chrono::Utc::now().timestamp() - 1;
    let packed = state.pack(svc.crypto()).unwrap();

    let err = svc
        .handle_continue(&packed, tenant, Some(ctx), &cookies)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Authorize(AuthorizeError::StateExpired))
    ));
}

#[sqlx::test]
async fn prompt_none_missing_cookie_returns_error(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies_with_secret = empty_cookies();

    let (packed, _verifier) = make_packed_authorize_state(
        &svc,
        &cookies_with_secret,
        tenant,
        client,
        user_id,
        Prompt::None,
        false,
    );

    // Другие cookies — без auth_secret
    let cookies_empty = empty_cookies();

    let err = svc
        .handle_continue(&packed, tenant, None, &cookies_empty)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Format(
            lib_auth::errors::FormatError::MissingAuthSecret
        ))
    ));
}
