use crate::{
    state::AppState,
    web::{
        middleware::no_store,
        oauth2::{
            authorize::{continue_authorize, first_authorize},
            confirm::{confirm_form, confirm_submit},
            token::token,
        },
    },
};
use axum::http::{HeaderName, HeaderValue, StatusCode};
use axum::{
    Router, middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};

mod authorize;
mod confirm;
mod login;
mod token;

pub fn routes(state: AppState) -> Router<()> {
    let token_route = Router::new()
        .route("/token", post(token))
        .layer(middleware::from_fn(no_store));

    Router::new()
        .route("/authorize", get(first_authorize))
        .route("/authorize/continue", get(continue_authorize))
        .route("/authorize/confirm", get(confirm_form).post(confirm_submit))
        .route("/login", get(login::get_login).post(login::post_login))
        .merge(token_route)
        .with_state(state)
}

pub(crate) mod htmx {
    use axum::http::{HeaderName, HeaderValue, StatusCode};
    use axum::response::{IntoResponse, Response};

    const HX_REDIRECT: HeaderName = HeaderName::from_static("hx-redirect");

    pub fn redirect(url: String) -> Response {
        let mut res = StatusCode::NO_CONTENT.into_response();
        res.headers_mut().insert(
            HX_REDIRECT,
            HeaderValue::from_str(&url).expect("valid header"),
        );
        res
    }
}
