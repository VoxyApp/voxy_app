use std::sync::Arc;

// src/services/session_service.rs
use crate::models::auth::session::Session;
use lib_web::{
    auth::errors::NotFoundError,
    core::{ctx::Ctx, db::ScyllaClient},
    protocol::identifiers::{SessionId, TenantId, UserId},
    Error, Result,
};
use tracing::debug;

#[derive(Clone)]
pub struct SessionService {
    scylla: Arc<ScyllaClient>,
}

impl SessionService {
    pub fn new(scylla: Arc<ScyllaClient>) -> Self {
        Self { scylla }
    }

    /// Create new session from context
    pub async fn create(
        &self,
        ctx: &Ctx,
        ip_address: Option<String>,
        user_agent: Option<String>,
    ) -> Result<(Session, [u8; 32])> {
        let (session, refresh_secret) = Session::create(ctx, ip_address, user_agent)?;
        self.scylla.insert(&session).await?;
        debug!("Session created: {}", session.id);
        Ok((session, refresh_secret))
    }

    /// Find session by id and tenant
    pub async fn find_by_id_and_tenant(
        &self,
        session_id: SessionId,
        tenant_id: TenantId,
    ) -> Result<Session> {
        self.scylla
            .get(Session::find_by_id_and_tenant_id(session_id, tenant_id))
            .await
            .map_err(|_| Error::OAuth2(NotFoundError::Session.into()))
    }

    /// Update session
    pub async fn update(&self, session: &Session) -> Result<()> {
        self.scylla.update(session).await?;
        Ok(())
    }

    /// Revoke all user sessions except current

    pub async fn revoke_all_except(
        &self,
        user_id: UserId,
        tenant_id: TenantId,
        current_session_id: SessionId,
    ) -> Result<usize> {
        let sessions = self
            .scylla
            .stream(Session::find_by_user_id_and_tenant_id(user_id, tenant_id))
            .await?
            .try_collect()
            .await
            .map_err(|e| Error::Scylla(e.into()))?;

        let mut revoked = 0;
        for mut session in sessions {
            if session.id != current_session_id && !session.is_revoked {
                session.revoke();
                self.scylla.update(&session).await?;
                revoked += 1;
            }
        }

        Ok(revoked)
    }

    /// Refresh session (rotate expiry)
    pub async fn refresh(&self, mut session: Session) -> Result<Session> {
        session.handle_token_request()?;
        self.scylla.update(&session).await?;
        Ok(session)
    }
}
