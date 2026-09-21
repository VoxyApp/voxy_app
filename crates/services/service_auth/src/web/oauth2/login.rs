use crate::{
    models::auth::{
        authorize::PackedAuthorizeState,
        login::{LoginForm, LoginParams},
    },
    services::UserService,
    state::AuthState,
    web::oauth2::utils,
};
use askama::Template;
use axum::{
    extract::{Query, State},
    response::{Html, IntoResponse, Redirect},
    Form,
};
use lib_web::{
    auth::errors::AuthorizeError,
    core::ctx::Ctx,
    protocol::identifiers::{ClientId, IdUuid, SessionId},
    utils::cookie,
    validate::Validated,
    Error, Result,
};
use tower_cookies::Cookies;
use tracing::{debug, info};

use crate::service_config;

#[derive(Debug, Template)]
#[template(path = "login.html")]
pub struct LoginTemplate {
    pub packed: String,
    pub username: Option<String>,
}

pub async fn api_get_login_form(
    Validated(Query(params)): Validated<Query<LoginParams>>,
) -> Result<impl IntoResponse> {
    debug!("{:<12} - api_login_form_handler", "HANDLER");

    let login_template = LoginTemplate {
        packed: params.packed,
        username: params.username,
    };

    let page = login_template.render().map_err(|_| Error::RenderError)?;
    Ok(Html(page))
}

pub async fn api_post_login_handler(
    cookies: Cookies,
    State(state): State<AuthState>,
    Validated(Form(form)): Validated<Form<LoginForm>>,
) -> Result<impl IntoResponse> {
    debug!("{:<12} - api_login_handler", "HANDLER");

    // 1. Распаковываем state
    let mut auth_state = PackedAuthorizeState::unpack(&form.packed)
        .map_err(|_| Error::OAuth2(AuthorizeError::InvalidState.into()))?;

    // 2. Проверяем state
    let secret = utils::get_auth_secret(&cookies)?;
    auth_state.check(&secret)?;

    // 3. Получаем и валидируем пользователя через UserService
    let user = state
        .user_service
        .validate_by_credentials(
            &form.username,
            form.password.as_bytes(),
            auth_state.attributes.tenant_id,
            auth_state.perms,
        )
        .await?;

    // 4. Создаем атрибуты
    let updated_attributes = UserService::attributes_from_user(&user);

    // 5. СОЗДАЕМ СЕССИЮ ДЛЯ AUTH-CLIENT
    let ctx = Ctx::builder()
        .user_id(user.id)
        .client_id(ClientId::from_uuid(service_config().ISSUER_UUID))
        .session_id(SessionId::now_v7())
        .attributes(updated_attributes)
        .perms(user.perms)
        .build()?;

    let (session, refresh_secret) = state.session_service.create(&ctx, None, None).await?;

    // 6. Создаем токены через TokenService
    let access_token = state.token_service.generate_access_token(
        Some(user.id),
        ClientId::from_uuid(service_config().ISSUER_UUID),
        session.id,
        user.perms,
        updated_attributes,
    )?;

    let refresh_token = state.token_service.generate_refresh_token(
        Some(user.id),
        ClientId::from_uuid(service_config().ISSUER_UUID),
        session.id,
        updated_attributes.tenant_id,
        refresh_secret,
    )?;

    // Устанавливаем токен в куки
    cookie::set_access_token(
        &cookies,
        access_token,
        service_config().ACCESS_TOKEN_DURATION_SEC,
    );
    cookie::set_refresh_token(
        &cookies,
        refresh_token,
        service_config().REFRESH_TOKEN_DURATION_SEC,
    );

    // 7. Обновляем state с user_id
    auth_state = auth_state.with_user(user.id, user.perms, updated_attributes);

    // 8. Переупаковываем
    let new_packed = auth_state.pack()?;

    info!("Redirect to /authorize/continue");
    Ok(Redirect::to(&format!(
        "/authorize/continue?packed={}",
        new_packed
    )))
}
