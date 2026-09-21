use crate::log::ClientError;
use axum::http::StatusCode;

mod ctx_ext;
mod oauth2;
mod pwd;
mod token;

pub trait IntoClientError {
    #[allow(unreachable_patterns)]
    fn client_status_and_error(&self) -> (StatusCode, ClientError);
}
