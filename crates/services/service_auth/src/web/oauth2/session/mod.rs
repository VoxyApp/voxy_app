use crate::models::auth::session::Session;
use crate::web::auth::session::models::SessionInfo;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Json;
use axum::{routing::post, Router};
use chrono::Utc;
use grapple_utils::cuuid::CUuid;
use lib_web::auth::errors::SessionError;
use lib_web::core::mm::ModelManager;
use lib_web::middleware::mw_auth::CtxW;
use lib_web::state::BaseState;
use lib_web::validate::Validated;
use lib_web::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;
use tower_cookies::Cookies;
use tracing::debug;

mod models;

pub fn routes(state: BaseState) -> Router {
    Router::new()
        .route("/", get(list_sessions)) // GET  /session
        .route("/current", get(get_current_session)) // GET  /session/current
        .route("/activity", get(session_activity)) // GET  /session/activity
        .route("/revoke-all", post(revoke_all_sessions)) // POST /session/revoke-all
        .route("/:id", get(get_session)) // GET  /session/:id
        .route("/:id/revoke", post(revoke_session)) // POST /session/:id/revoke
        .with_state(state)
}

// ==================== QUERY PARAMS ====================
#[derive(Debug, Deserialize)]
pub struct ListSessionsQuery {
    pub include_revoked: Option<bool>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct ActivityQuery {
    pub days: Option<u32>,
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct RevokeAllBody {
    pub exclude_current: Option<bool>,
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct RevokeSessionBody {
    pub reason: Option<String>,
}

// ==================== GET /session ====================
pub async fn list_sessions(
    CtxW(ctx): CtxW,
    Validated(Query(query)): Validated<Query<ListSessionsQuery>>,
    State(mm): State<Arc<ModelManager>>,
) -> Result<impl IntoResponse> {
    debug!("{:<12} - list_sessions", "HANDLER");

    let user_id = ctx.user_id().ok_or_else(|| Error::Unauthorized)?;
    let current_session_id = ctx.session_id();

    let scylla = mm.scylla_unwrap();

    // Получаем сессии пользователя
    let mut sessions = scylla
        .stream(Session::find_by_user_id(user_id))
        .await
        .map_err(|_| Error::OAuth2(SessionError::FetchFailed.into()))?;

    // Фильтруем по is_revoked если нужно
    if !query.include_revoked.unwrap_or(false) {
        sessions.retain(|s| !s.is_revoked);
    }

    // Пагинация
    let total = sessions.len();
    let offset = query.offset.unwrap_or(0) as usize;
    let limit = query.limit.unwrap_or(20) as usize;

    let paginated_sessions: Vec<SessionInfo> = sessions
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|s| SessionInfo::from_model(s, current_session_id))
        .collect();

    Ok(Json(ListSessionsResponse {
        sessions: paginated_sessions,
        total,
        offset: offset as u32,
        limit: limit as u32,
    }))
}

// ==================== GET /session/current ====================
pub async fn get_current_session(
    CtxW(ctx): CtxW,
    State(mm): State<Arc<ModelManager>>,
) -> Result<impl IntoResponse> {
    debug!("{:<12} - get_current_session", "HANDLER");

    let session_id = ctx.session_id().ok_or_else(|| Error::Unauthorized)?;

    let scylla = mm.scylla_unwrap();
    let session = scylla
        .get(Session::find_by_id(session_id))
        .await
        .map_err(|_| Error::OAuth2(SessionError::NotFound.into()))?;

    Ok(Json(SessionInfo::from_model(session, Some(session_id))))
}

// ==================== GET /session/activity ====================
pub async fn session_activity(
    CtxW(ctx): CtxW,
    Validated(Query(query)): Validated<Query<ActivityQuery>>,
    State(mm): State<Arc<ModelManager>>,
) -> Result<impl IntoResponse> {
    debug!("{:<12} - session_activity", "HANDLER");

    let user_id = ctx.user_id().ok_or_else(|| Error::Unauthorized)?;

    let days = query.days.unwrap_or(7);
    let limit = query.limit.unwrap_or(50) as usize;

    let cutoff = Utc::now() - chrono::Duration::days(days as i64);

    let scylla = mm.scylla_unwrap();
    let sessions = scylla
        .stream(Session::find_by_user_id(user_id))
        .await
        .map_err(|_| Error::OAuth2(SessionError::FetchFailed.into()))?;

    let activity: Vec<SessionActivity> = sessions
        .into_iter()
        .filter(|s| s.last_activity > cutoff && !s.is_revoked)
        .take(limit)
        .map(|s| SessionActivity {
            session_id: s.id,
            last_activity: s.last_activity,
            ip_address: s.ip_address,
            user_agent: s.user_agent.clone(),
            device_info: crate::web::auth::helpers::parse_user_agent(&s.user_agent),
        })
        .collect();

    Ok(Json(ActivityResponse { days, activity }))
}

// ==================== POST /session/revoke-all ====================
pub async fn revoke_all_sessions(
    CtxW(ctx): CtxW,
    Validated(Json(body)): Validated<Json<RevokeAllBody>>,
    State(mm): State<Arc<ModelManager>>,
) -> Result<impl IntoResponse> {
    debug!("{:<12} - revoke_all_sessions", "HANDLER");

    let user_id = ctx.user_id().ok_or_else(|| Error::Unauthorized)?;
    let current_session_id = ctx.session_id();
    let exclude_current = body.exclude_current.unwrap_or(true);

    let scylla = mm.scylla_unwrap();
    let sessions = scylla
        .stream(Session::find_by_user_id(user_id))
        .await
        .map_err(|_| Error::OAuth2(SessionError::FetchFailed.into()))?;

    let mut revoked_count = 0;
    let mut failed_count = 0;

    for mut session in sessions {
        // Пропускаем текущую если нужно
        if exclude_current && Some(session.id) == current_session_id {
            continue;
        }

        if !session.is_revoked {
            session.revoke();
            session.mtime = Utc::now();

            match scylla.update(&session).await {
                Ok(_) => {
                    revoked_count += 1;

                    // Здесь можно отправить событие в NATS
                    // emit!(AuthEvent::SessionRevoked {
                    //     user_id,
                    //     session_id: session.id,
                    //     reason: RevokeReason::UserInitiated,
                    //     timestamp: Utc::now(),
                    // });
                }
                Err(_) => {
                    failed_count += 1;
                    warn!("Failed to revoke session {}", session.id);
                }
            }
        }
    }

    info!(
        user_id = %user_id,
        revoked_count,
        failed_count,
        exclude_current,
        "All sessions revoked"
    );

    Ok(Json(RevokeAllResponse {
        success: true,
        revoked_count,
        failed_count,
        current_session_kept: exclude_current,
    }))
}

// ==================== GET /session/:id ====================
pub async fn get_session(
    CtxW(ctx): CtxW,
    Path(session_id): Path<SessionId>,
    State(mm): State<Arc<ModelManager>>,
) -> Result<impl IntoResponse> {
    debug!("{:<12} - get_session {}", "HANDLER", session_id);

    let user_id = ctx.user_id().ok_or_else(|| Error::Unauthorized)?;
    let current_session_id = ctx.session_id();

    let scylla = mm.scylla_unwrap();
    let session = scylla
        .get(Session::find_by_id(session_id))
        .await
        .map_err(|_| Error::OAuth2(SessionError::NotFound.into()))?;

    // Проверяем что сессия принадлежит пользователю
    if session.user_id != Some(user_id) {
        return Err(Error::Forbidden);
    }

    Ok(Json(SessionInfo::from_model(session, current_session_id)))
}

// ==================== POST /session/:id/revoke ====================
pub async fn revoke_session(
    CtxW(ctx): CtxW,
    Path(session_id): Path<SessionId>,
    Validated(Json(body)): Validated<Json<RevokeSessionBody>>,
    State(mm): State<Arc<ModelManager>>,
) -> Result<impl IntoResponse> {
    debug!("{:<12} - revoke_session {}", "HANDLER", session_id);

    let user_id = ctx.user_id().ok_or_else(|| Error::Unauthorized)?;
    let current_session_id = ctx.session_id();

    // Нельзя удалить текущую сессию через этот эндпоинт
    if Some(session_id) == current_session_id {
        return Err(Error::OAuth2(SessionError::CannotRevokeCurrent.into()));
    }

    let scylla = mm.scylla_unwrap();
    let mut session = scylla
        .get(Session::find_by_id(session_id))
        .await
        .map_err(|_| Error::OAuth2(SessionError::NotFound.into()))?;

    // Проверяем что сессия принадлежит пользователю
    if session.user_id != Some(user_id) {
        return Err(Error::Forbidden);
    }

    if session.is_revoked {
        return Err(Error::OAuth2(SessionError::AlreadyRevoked.into()));
    }

    // Отзываем сессию
    session.revoke();
    session.mtime = Utc::now();

    scylla
        .update(&session)
        .await
        .map_err(|_| Error::OAuth2(SessionError::RevokeFailed.into()))?;

    info!(
        session_id = %session_id,
        user_id = %user_id,
        reason = body.reason.as_deref().unwrap_or("user_initiated"),
        "Session revoked"
    );

    // Здесь можно отправить событие в NATS
    // emit!(AuthEvent::SessionRevoked {
    //     user_id,
    //     session_id,
    //     reason: RevokeReason::UserInitiated,
    //     timestamp: Utc::now(),
    // });

    Ok(Json(RevokeSessionResponse {
        success: true,
        session_id,
        revoked_at: Utc::now(),
    }))
}
