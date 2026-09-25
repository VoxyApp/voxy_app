//! Static files serving: `WEB_FOLDER` → `/`.
//!
//! Используется для CSS, favicon, любых JS-ассетов.
//! HTML-страницы рендерит Askama, не эта служба.

use axum::handler::HandlerWithoutStateExt;
use axum::http::StatusCode;
use axum::routing::{MethodRouter, any_service};
use tower_http::services::ServeDir;

/// Serve `WEB_FOLDER` as static root.
///
/// Any 404 inside `ServeDir` falls through to a plain `404 Not Found`.
pub fn serve_dir(web_folder: &'static str) -> MethodRouter {
    async fn handle_404() -> (StatusCode, &'static str) {
        (StatusCode::NOT_FOUND, "Resource not found.")
    }

    any_service(ServeDir::new(web_folder).not_found_service(handle_404.into_service()))
}
