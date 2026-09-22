use crate::{
    models::auth::{
        authorize::PackedAuthorizeState,
        confirm::{ConfirmParams, ConfirmRequest},
    },
    state::AuthState,
    web::oauth2::utils,
};
use askama::Template;
use axum::{
    extract::{Query, State},
    response::{Html, IntoResponse, Redirect},
    Json,
};
use lib_web::{
    auth::errors::{AuthorizeError, MissingError},
    middleware::mw_auth::CtxW,
    protocol::{identifiers::ClientId, Lang, PermMask},
    utils::UriBuilder,
    validate::Validated,
    Error, Result,
};
use std::collections::HashMap;
use tower_cookies::Cookies;
use tracing::{debug, info};

#[derive(Debug)]
pub struct PermissionInfo {
    pub bit: u8,
    pub name: String,
    pub description: String,
}

fn get_all_perms(lang: Lang) -> HashMap<u8, (&'static str, &'static str)> {
    let mut all_perms = HashMap::new();

    match lang {
        Lang::Ru => {
            all_perms.insert(0, ("чтение", "Чтение данных"));
            all_perms.insert(1, ("запись", "Запись данных"));
            all_perms.insert(2, ("удаление", "Удаление данных"));
            all_perms.insert(3, ("админ", "Админ доступ"));
        }
        Lang::Es => {
            all_perms.insert(0, ("leer", "Leer datos"));
            all_perms.insert(1, ("escribir", "Escribir datos"));
            all_perms.insert(2, ("borrar", "Borrar datos"));
            all_perms.insert(3, ("admin", "Acceso admin"));
        }
        _ => {
            // en по умолчанию
            all_perms.insert(0, ("read", "Read data"));
            all_perms.insert(1, ("write", "Write data"));
            all_perms.insert(2, ("delete", "Delete data"));
            all_perms.insert(3, ("admin", "Admin access"));
        }
    }

    all_perms
}

fn get_filtered_perms(requested_mask: PermMask, lang: Lang) -> Vec<PermissionInfo> {
    let all_perms = get_all_perms(lang);
    let mut result = Vec::new();

    for (bit, (name, desc)) in all_perms {
        let mask = 1u128 << bit;
        if (requested_mask.0 & mask) != 0 {
            result.push(PermissionInfo {
                bit,
                name: name.to_string(),
                description: desc.to_string(),
            });
        }
    }

    result.sort_by_key(|p| p.bit);
    result
}

#[derive(Template)]
#[template(path = "confirm.html")]
pub struct ConfirmTemplate {
    pub client_id: ClientId,
    pub packed: String,
    pub permissions: Vec<PermissionInfo>,
}

pub async fn get_confirm_form(
    cookies: Cookies,
    CtxW(ctx): CtxW,
    Validated(Query(params)): Validated<Query<ConfirmParams>>,
) -> Result<impl IntoResponse> {
    debug!("{:<12} - get_confirm_form", "HANDLER");
    info!("GET CONFIRMATION FORM");

    let auth_state = PackedAuthorizeState::unpack(&params.packed)
        .map_err(|_| Error::OAuth2(AuthorizeError::InvalidState.into()))?;

    let user_id = ctx
        .user_id()
        .ok_or_else(|| Error::OAuth2(MissingError::UserId.into()))?;

    let secret = utils::get_auth_secret(&cookies)?;
    auth_state.check_with_user(&secret, user_id)?;

    let permissions = if let Some(requested) = auth_state.perms {
        get_filtered_perms(requested, auth_state.lang)
    } else {
        Vec::new()
    };

    let template = ConfirmTemplate {
        client_id: auth_state.client_id(),
        packed: params.packed,
        permissions,
    };

    let page = template.render().map_err(|_| Error::RenderError)?;
    Ok(Html(page))
}

pub async fn post_confirm_handler(
    cookies: Cookies,
    State(state): State<AuthState>,
    CtxW(ctx): CtxW,
    Validated(Json(req)): Validated<Json<ConfirmRequest>>,
) -> Result<impl IntoResponse> {
    debug!("{:<12} - post_confirm_handler", "HANDLER");

    let mut auth_state = PackedAuthorizeState::unpack(&req.packed)
        .map_err(|_| Error::OAuth2(AuthorizeError::InvalidState.into()))?;

    let secret = utils::get_auth_secret(&cookies)?;
    let user_id = ctx
        .user_id()
        .ok_or_else(|| Error::OAuth2(MissingError::UserId.into()))?;

    auth_state.check_with_user(&secret, user_id)?;

    if !req.confirmed {
        utils::remove_auth_secret(&cookies);
        let redirect_uri = auth_state.redirect_uri_str()?;

        return Ok(Redirect::to(
            &UriBuilder::new(redirect_uri)
                .with_error_str("access_denied")
                .with_state_str(&auth_state.original_state().to_base64())
                .build(true),
        ));
    }

    auth_state = auth_state.with_consent(req.approved_perms);
    let code = super::generate_code(auth_state, &cookies, &state.redis_service).await?;

    Ok(Redirect::to(&code))
}
