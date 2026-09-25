use axum::{Router, routing::get};

use crate::{
    state::AppState,
    web::oauth2::authorize::{continue_authorize, first_authorize},
};

mod authorize;

pub fn routes(state: AppState) -> Router<()> {
    Router::new()
        .route("/authorize", get(first_authorize))
        .route("/authorize/continue", get(continue_authorize))
        .with_state(state)
}
