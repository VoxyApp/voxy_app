use axum::{
    Router, middleware,
    routing::{get, post},
};

use crate::{
    state::AppState,
    web::{
        middleware::no_store,
        oauth2::{
            authorize::{continue_authorize, first_authorize},
            confirm::{confirm_form, confirm_submit},
            login::login,
            token::token,
        },
    },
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
        .route("/login", get(login))
        .merge(token_route)
        .with_state(state)
}
