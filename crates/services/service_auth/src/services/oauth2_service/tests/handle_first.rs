use crate::ctx::CtxKind;

use super::*;

// =============================================================
// Обычные flow
// =============================================================

#[sqlx::test]
async fn no_session_default_prompt_redirects_to_login(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let outcome = svc
        .handle_authorize_first(authorize_params(client, None, None), tenant, None, &cookies)
        .await
        .unwrap();

    assert!(matches!(outcome, AuthorizeOutcome::RedirectToLogin { .. }));
}

#[sqlx::test]
async fn prompt_login_redirects_to_login(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();
    let ctx = ctx_for(user_id, client, tenant);

    let outcome = svc
        .handle_authorize_first(
            authorize_params(client, Some(Prompt::Login), None),
            tenant,
            Some(ctx),
            &cookies,
        )
        .await
        .unwrap();

    assert!(matches!(outcome, AuthorizeOutcome::RedirectToLogin { .. }));
}

#[sqlx::test]
async fn prompt_submit_with_session_redirects_to_continue(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();
    let ctx = ctx_for(user_id, client, tenant);

    let outcome = svc
        .handle_authorize_first(
            authorize_params(client, Some(Prompt::Submit), None),
            tenant,
            Some(ctx),
            &cookies,
        )
        .await
        .unwrap();

    assert!(matches!(
        outcome,
        AuthorizeOutcome::RedirectToContinue { .. }
    ));
}

#[sqlx::test]
async fn prompt_submit_without_ctx_redirects_to_login(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let outcome = svc
        .handle_authorize_first(
            authorize_params(client, Some(Prompt::Submit), None),
            tenant,
            None,
            &cookies,
        )
        .await
        .unwrap();

    assert!(matches!(outcome, AuthorizeOutcome::RedirectToLogin { .. }));
}

// =============================================================
// Валидация клиента / perms
// =============================================================

#[sqlx::test]
async fn requested_perms_exceed_client(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client_with_perms(&pool, tenant, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let err = svc
        .handle_authorize_first(
            authorize_params(client, None, Some(PermMask::from_bits(0b0011))),
            tenant,
            None,
            &cookies,
        )
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Authorize(
            AuthorizeError::InsufficientClientPermissions
        ))
    ));
}

#[sqlx::test]
async fn inactive_client(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;

    sqlx::query("UPDATE clients SET is_active = false WHERE tenant_id = $1 AND id = $2")
        .bind(tenant.as_db())
        .bind(client.as_db())
        .execute(&pool)
        .await
        .unwrap();

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let err = svc
        .handle_authorize_first(authorize_params(client, None, None), tenant, None, &cookies)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Authorize(
            AuthorizeError::ClientIsDeactivated
        ))
    ));
}

#[sqlx::test]
async fn redirect_uri_not_allowed(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let mut params = authorize_params(client, None, None);
    params.redirect_uri = RedirectUri::from_str("https://evil.com/cb");

    let err = svc
        .handle_authorize_first(params, tenant, None, &cookies)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Authorize(
            AuthorizeError::RedirectUriNotAllowed
        ))
    ));
}

#[sqlx::test]
async fn ctx_tenant_mismatch(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let ta = make_tenant(&pool, "a").await;
    let tb = make_tenant(&pool, "b").await;
    let client = make_client(&pool, ta).await;
    let user_id = make_user(&pool, ta).await;
    link_role(&pool, ta, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    // ctx из тенанта tb, а запрос — в ta
    let ctx = ctx_for(user_id, client, tb);

    let err = svc
        .handle_authorize_first(
            authorize_params(client, Some(Prompt::Submit), None),
            ta,
            Some(ctx),
            &cookies,
        )
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::CtxError(crate::ctx::CtxError::TenantNotFound)
    ));
}

// =============================================================
// prompt=none → OIDC error redirect
// =============================================================

#[sqlx::test]
async fn prompt_none_without_session_redirects_to_client_error(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let outcome = svc
        .handle_authorize_first(
            authorize_params(client, Some(Prompt::None), None),
            tenant,
            None,
            &cookies,
        )
        .await
        .unwrap();

    match outcome {
        AuthorizeOutcome::RedirectToClientError(err) => {
            assert_eq!(err.error, "login_required");
            let url = err.to_url().unwrap();
            assert!(url.contains("error=login_required"), "url = {url}");
            assert!(url.contains("state="), "url = {url}");
        }
        other => panic!("expected RedirectToClientError, got {other:?}"),
    }
}

#[sqlx::test]
async fn prompt_none_with_client_session_redirects_to_client_error(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    // ctx есть, но user_id = None (client_credentials-сессия)
    let ctx = crate::ctx::Ctx {
        kind: CtxKind::Access,
        user_id: None,
        client_id: client,
        session_id: Some(SessionId::now_v7()),
        attributes: attrs_for(tenant),
        perms: PermMask::none(),
    };

    let outcome = svc
        .handle_authorize_first(
            authorize_params(client, Some(Prompt::None), None),
            tenant,
            Some(ctx),
            &cookies,
        )
        .await
        .unwrap();

    match outcome {
        AuthorizeOutcome::RedirectToClientError(err) => {
            assert_eq!(err.error, "login_required");
        }
        other => panic!("expected RedirectToClientError, got {other:?}"),
    }
}

#[sqlx::test]
async fn prompt_none_with_deactivated_user_redirects_to_client_error(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user_full(&pool, tenant, "alice", None, None, false, false).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();
    let ctx = ctx_for(user_id, client, tenant);

    let outcome = svc
        .handle_authorize_first(
            authorize_params(client, Some(Prompt::None), None),
            tenant,
            Some(ctx),
            &cookies,
        )
        .await
        .unwrap();

    match outcome {
        AuthorizeOutcome::RedirectToClientError(err) => {
            assert_eq!(err.error, "login_required");
        }
        other => panic!("expected RedirectToClientError, got {other:?}"),
    }
}

#[sqlx::test]
async fn prompt_none_with_deleted_user_redirects_to_client_error(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user_full(&pool, tenant, "alice", None, None, true, true).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();
    let ctx = ctx_for(user_id, client, tenant);

    let outcome = svc
        .handle_authorize_first(
            authorize_params(client, Some(Prompt::None), None),
            tenant,
            Some(ctx),
            &cookies,
        )
        .await
        .unwrap();

    match outcome {
        AuthorizeOutcome::RedirectToClientError(err) => {
            assert_eq!(err.error, "login_required");
        }
        other => panic!("expected RedirectToClientError, got {other:?}"),
    }
}

#[sqlx::test]
async fn prompt_none_with_valid_session_redirects_to_continue(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;
    let user_id = make_user(&pool, tenant).await;
    link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();
    let ctx = ctx_for(user_id, client, tenant);

    let outcome = svc
        .handle_authorize_first(
            authorize_params(client, Some(Prompt::None), None),
            tenant,
            Some(ctx),
            &cookies,
        )
        .await
        .unwrap();

    assert!(matches!(
        outcome,
        AuthorizeOutcome::RedirectToContinue { .. }
    ));
}

// =============================================================
// prompt=none: security-инварианты
// (валидация клиента/redirect_uri/tenant ДО prompt-ветки)
// =============================================================

#[sqlx::test]
async fn prompt_none_redirect_uri_not_allowed_returns_error(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let mut params = authorize_params(client, Some(Prompt::None), None);
    params.redirect_uri = RedirectUri::from_str("https://evil.com/cb");

    let err = svc
        .handle_authorize_first(params, tenant, None, &cookies)
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Authorize(
            AuthorizeError::RedirectUriNotAllowed
        ))
    ));
}

#[sqlx::test]
async fn prompt_none_inactive_client_returns_error(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let tenant = make_tenant(&pool, "t1").await;
    let client = make_client(&pool, tenant).await;

    sqlx::query("UPDATE clients SET is_active = false WHERE tenant_id = $1 AND id = $2")
        .bind(tenant.as_db())
        .bind(client.as_db())
        .execute(&pool)
        .await
        .unwrap();

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();

    let err = svc
        .handle_authorize_first(
            authorize_params(client, Some(Prompt::None), None),
            tenant,
            None,
            &cookies,
        )
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::Auth(lib_auth::Error::Authorize(
            AuthorizeError::ClientIsDeactivated
        ))
    ));
}

#[sqlx::test]
async fn prompt_none_ctx_tenant_mismatch_returns_error(pool: sqlx::PgPool) {
    let redis = make_redis().await;
    let ta = make_tenant(&pool, "a").await;
    let tb = make_tenant(&pool, "b").await;
    let client = make_client(&pool, ta).await;
    let user_id = make_user(&pool, ta).await;
    link_role(&pool, ta, user_id, PermMask::from_bits(0b0001)).await;

    let svc = make_oauth2_service(pool, redis).await;
    let cookies = empty_cookies();
    let ctx = ctx_for(user_id, client, tb); // tb, не ta

    let err = svc
        .handle_authorize_first(
            authorize_params(client, Some(Prompt::None), None),
            ta,
            Some(ctx),
            &cookies,
        )
        .await
        .unwrap_err();

    assert!(matches!(
        err,
        crate::Error::CtxError(crate::ctx::CtxError::TenantNotFound)
    ));
}
