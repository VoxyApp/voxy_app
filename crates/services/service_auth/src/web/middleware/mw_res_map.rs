use std::sync::Arc;

use axum::{
    Json,
    body::Body,
    extract::Request,
    http::{Method, Uri},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::{json, to_value};
use tracing::debug;

use crate::error::{Error, IntoClientError, Result};
use crate::web::log::log_request;
use crate::web::middleware::mw_auth::CtxW;
use crate::web::middleware::mw_req_stamp::ReqStamp;

pub async fn mw_response_map(
    ctx: Result<CtxW>,
    uri: Uri,
    req_method: Method,
    req_stamp: ReqStamp,
    res: Response,
) -> Response {
    let ctx_opt = ctx.map(|ctx| ctx.0).ok();

    debug!("{:<12} - mw_response_map", "RES_MAPPER");

    // -- Get the eventual response error.
    let web_error = res.extensions().get::<Arc<Error>>().map(Arc::as_ref);
    let client_status_error = web_error.map(|se| se.client_status_and_error());

    // -- If client error, build the new response.
    let error_response = client_status_error
        .as_ref()
        .map(|(status_code, client_error)| {
            let client_error = to_value(client_error).ok();
            let message = client_error.as_ref().and_then(|v| v.get("message"));
            let detail = client_error.as_ref().and_then(|v| v.get("detail"));

            let client_error_body = json!({
                "id": req_stamp.uuid,
                "error": {
                    "message": message,
                    "data": {
                        "req_uuid": req_stamp.uuid,
                        "detail": detail
                    },
                }
            });

            debug!("CLIENT ERROR BODY:\n{client_error_body}");

            (*status_code, Json(client_error_body)).into_response()
        });

    // -- Build and log the server log line.
    let client_error = client_status_error.unzip().1;

    // Логируем ДО возврата ответа. Ошибки логирования игнорируем,
    // чтобы не сломать основной поток.
    if let Err(e) = log_request(req_method, uri, req_stamp, ctx_opt, web_error, client_error).await
    {
        debug!("log_request failed: {e:?}");
    }

    debug!("\n");

    error_response.unwrap_or(res)
}
