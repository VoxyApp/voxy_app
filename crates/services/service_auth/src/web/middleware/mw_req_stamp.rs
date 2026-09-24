use axum::{
    body::Body, extract::FromRequestParts, http::Request, http::request::Parts, middleware::Next,
    response::Response,
};
use grapple_utils::time::now_utc;
use lib_protocol::identifiers::{IdUuid, RequestId};
use tower_cookies::cookie::time::OffsetDateTime;
use tracing::debug;

use crate::error::{Error, Result};

/// Per-request stamp: уникальный `RequestId` + время входа.
///
/// Ставится самым первым middleware'ом, живёт в extensions.
#[derive(Debug, Clone)]
pub struct ReqStamp {
    pub uuid: RequestId,
    pub time_in: OffsetDateTime,
}

pub async fn mw_req_stamp_resolver(mut req: Request<Body>, next: Next) -> Result<Response> {
    debug!("{:<12} - mw_req_stamp_resolver", "MIDDLEWARE");

    let time_in = now_utc();
    let uuid = RequestId::new_v4();

    req.extensions_mut().insert(ReqStamp { uuid, time_in });

    Ok(next.run(req).await)
}

impl<S: Send + Sync> FromRequestParts<S> for ReqStamp {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self> {
        parts
            .extensions
            .get::<ReqStamp>()
            .cloned()
            .ok_or(Error::ReqStampNotInReqExt)
    }
}
