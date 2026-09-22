use chrono::{Duration, Utc};
use lib_web::auth::token::Attributes;
use lib_web::core::ctx::Ctx;
use lib_web::core::db::scylla::query::{CharybdisQuery, ModelStream};
use lib_web::core::db::scylla::types::{Frozen, Int};
use lib_web::core::db::scylla::{
    charybdis,
    macros::charybdis_model,
    types::{Boolean, Text, Timestamp, Uuid},
};
use lib_web::protocol::identifiers::{ClientId, SessionId, TenantId, UserId};
use lib_web::protocol::rand;
use lib_web::protocol::{PermMask, Sha256Hash};
use lib_web::Result;
use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

use crate::models::auth::flags::FlagsUdt;
use crate::models::auth::region::RegionUdt;
use crate::models::auth::trust_level::TrustLevelUdt;
use crate::service_config;

#[charybdis_model(
    table_name = sessions,
    partition_keys = [id, tenant_id],
    clustering_keys = [],

    global_secondary_indexes = [user_id, client_id],
    local_secondary_indexes = [],
)]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
/// Used for long-term store
pub struct Session {
    /// Session identifier
    pub id: Frozen<SessionId>,
    /// User identifier
    pub user_id: Option<Frozen<UserId>>,
    /// Creator identifier
    pub cid: UserId,
    /// Client identifier
    pub client_id: Frozen<ClientId>,
    /// Tenant identifier
    pub tenant_id: Frozen<TenantId>,

    pub region: RegionUdt,
    pub trust_level: TrustLevelUdt,
    pub flags: FlagsUdt,

    /// Hash of secret inside recent refresh token
    pub refresh_token_hash: Sha256Hash,

    /// Creation time
    pub ctime: Timestamp,
    /// Modify time
    pub mtime: Timestamp,
    /// Last activity timestamp
    pub last_activity: Timestamp,
    /// IPv4 address
    pub ip_address: Option<Text>,
    /// User-Agent used to instantiate session
    pub user_agent: Option<Text>,

    /// Expiration time
    pub exp_time: Timestamp,

    pub rotation_count: Int,

    /// Revoked session
    pub is_revoked: Boolean,
    /// Permissions
    pub perms: Uuid,
}

// Константы
const MAX_SESSION_LIFETIME: u64 = 365 * 24 * 60 * 60; // 1 year
const REFRESH_THRESHOLD: u64 = 7 * 24 * 60 * 60; // 7 days

#[allow(unused)]
impl Session {
    // === Основные публичные методы ===

    pub fn handle_token_request(&mut self) -> Result<bool> {
        let was_refreshed = self.try_refresh()?;
        self.touch();

        debug!(
            session_id = %self.id,
            user_id = ?self.user_id,
            client_id = ?self.client_id,
            refreshed = was_refreshed,
            "Token request handled",
        );

        Ok(was_refreshed)
    }

    pub fn create(
        ctx: &Ctx,
        ip_address: Option<String>,
        user_agent: Option<String>,
    ) -> Result<(Self, [u8; 32])> {
        let now = Utc::now();
        let exp = now + Duration::seconds(service_config().SESSION_EXP_DURATION_SEC as i64);

        // 1. Генерируем случайные 32 байта для refresh токена
        let refresh_secret = rand::random::<[u8; 32]>();
        let hash = Sha256Hash::from_secret(&refresh_secret);

        let session = Self {
            id: ctx.session_id(),
            user_id: ctx.user_id(),
            client_id: ctx.client_id(),
            cid: ctx.user_id().unwrap_or_default(),
            tenant_id: ctx.attributes().tenant_id,
            region: ctx.attributes().region.into(),
            trust_level: ctx.attributes().trust_level.into(),
            flags: ctx.attributes().flags.into(),

            ctime: now,
            mtime: now,
            exp_time: exp,

            rotation_count: 0,

            refresh_token_hash: hash,

            perms: Uuid::from_u128(ctx.perms().0),

            ip_address: ip_address.map(Into::into),
            user_agent: user_agent.map(Into::into),
            last_activity: now,

            is_revoked: false,
        };

        info!(
            session_id = %session.id,
            user_id = ?session.user_id,
            client_id = ?session.client_id,
            "New session created"
        );

        Ok((session, refresh_secret))
    }

    pub fn find_by_user_id_and_tenant_id(
        user_id: UserId,
        tenant_id: TenantId,
    ) -> CharybdisQuery<'static, (UserId, TenantId), Self, ModelStream> {
        CharybdisQuery::new(
            "SELECT * FROM sessions WHERE user_id = ? AND tenant_id = ?",
            charybdis::query::QueryValue::Owned((user_id, tenant_id)),
        )
    }

    pub fn verify_refresh_token(&self, secret: &[u8; 32]) -> bool {
        self.refresh_token_hash.verify(secret)
    }

    pub fn rotate_refresh_token(&mut self) -> [u8; 32] {
        let new_secret = rand::random::<[u8; 32]>();
        let hash = Sha256Hash::from_secret(&new_secret);

        self.refresh_token_hash = hash;
        self.rotation_count += 1;
        self.mtime = Utc::now();
        new_secret
    }

    // === Проверки валидности ===

    pub fn is_expired(&self) -> bool {
        Utc::now() >= self.exp_time
    }

    pub fn is_valid(&self) -> bool {
        !self.is_revoked && !self.is_expired()
    }

    // === Управление состоянием ===

    pub fn revoke(&mut self) {
        info!(
            session_id = %self.id,
            user_id = ?self.user_id,
            "Session revoked"
        );

        self.is_revoked = true;
        self.refresh_token_hash = Sha256Hash::ZERO;
        self.mtime = Utc::now();
    }

    pub fn attributes(&self) -> Attributes {
        Attributes {
            tenant_id: self.tenant_id,
            region: self.region.into(),
            trust_level: self.trust_level.into(),
            flags: self.flags.into(),
            _reserved: 0,
        }
    }

    pub fn touch(&mut self) {
        self.last_activity = Utc::now();
    }

    pub fn update_activity(&mut self, ip_address: Option<String>, user_agent: Option<String>) {
        let now = Utc::now();
        self.last_activity = now;
        self.mtime = now;

        if let Some(ip) = ip_address {
            self.ip_address = Some(ip.into());
        }
        if let Some(ua) = user_agent {
            self.user_agent = Some(ua.into());
        }
    }

    // === Управление perms ===

    /// Получить PermMask из Uuid
    pub fn perms_mask(&self) -> PermMask {
        PermMask(self.perms.as_u128())
    }

    pub fn has_perms(&self, required: PermMask) -> bool {
        self.perms_mask().has_all_mask(required)
    }

    pub fn has_any_perm(&self, required: PermMask) -> bool {
        self.perms_mask().has_any_mask(required)
    }

    pub fn add_perms(&mut self, add: PermMask) {
        info!(
            session_id = %self.id,
            perms = ?add,
            "Perms added to session"
        );

        let current = self.perms.as_u128();
        self.perms = Uuid::from_u128(current | add.0);
        self.mtime = Utc::now();
    }

    pub fn set_perms(&mut self, set: PermMask) {
        info!(
            session_id = %self.id,
            perms = ?set,
            "Perms set for session"
        );
        self.perms = Uuid::from_u128(set.0);
        self.mtime = Utc::now();
    }

    pub fn clear_perms(&mut self) {
        info!(
            session_id = %self.id,
            "All perms cleared for session"
        );
        self.perms = Uuid::nil();
        self.mtime = Utc::now();
    }

    pub fn remove_perms(&mut self, remove: PermMask) {
        info!(
            session_id = %self.id,
            perms = ?remove,
            "Perms removed from session"
        );

        let current = self.perms.as_u128();
        self.perms = Uuid::from_u128(current & !remove.0);
        self.mtime = Utc::now();
    }

    // === Внутренние методы ===

    fn try_refresh(&mut self) -> Result<bool> {
        if !self.is_valid() {
            warn!(
                session_id = %self.id,
                is_revoked = self.is_revoked,
                is_expired = self.is_expired(),
                "Session refresh attempted but session is invalid"
            );

            return Ok(false);
        }

        if self.requires_refresh(REFRESH_THRESHOLD) {
            let now = Utc::now();
            let max_lifetime = self.ctime + Duration::seconds(MAX_SESSION_LIFETIME as i64);
            let new_expiry =
                now + Duration::seconds(service_config().SESSION_EXP_DURATION_SEC as i64);

            if now >= max_lifetime {
                warn!(
                    session_id = %self.id,
                    user_id = ?self.user_id,
                    session_age_days = (now - self.ctime).num_days(),
                    "Session reached maximum lifetime, revoking"
                );

                self.revoke();
                return Ok(true);
            }

            info!(
                session_id = %self.id,
                user_id = ?self.user_id,
                old_expiry = %self.exp_time,
                new_expiry = %new_expiry.min(max_lifetime),
                "Session refreshed"
            );

            self.exp_time = new_expiry.min(max_lifetime);
            self.touch();
            return Ok(true);
        }

        Ok(false)
    }

    fn requires_refresh(&self, refresh_threshold_sec: u64) -> bool {
        let threshold = self.exp_time - Duration::seconds(refresh_threshold_sec as i64);
        Utc::now() >= threshold
    }
}
