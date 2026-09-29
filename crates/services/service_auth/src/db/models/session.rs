use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{ClientId, SessionId, TenantId, UserId},
    uuid,
};
use lib_sqlx::macros::Repo;

use crate::oauth2::{SessionSecret, expectations::SessionExpectations};

// =============================================================
// Домены
// =============================================================

/// Ссылка на сессию юзера — для `revoke_all_except`.
#[derive(Debug, Clone)]
pub struct UserSessionRef {
    pub tenant_id: TenantId,
    pub id: SessionId,
    pub user_id: Option<UserId>,
    pub is_revoked: bool,
}

/// Проекция для refresh-flow — читаем всё нужное для валидации.
///
/// `refresh_hash` остаётся сырым `[u8; 32]` — сравнивается через
/// `ct_eq_bytes` с `SessionSecret::hash()`, доменного типа нет.
#[derive(Debug, Clone)]
pub struct SessionRefreshCheck {
    pub tenant_id: TenantId,
    pub id: SessionId,
    pub user_id: Option<UserId>,
    pub client_id: ClientId,
    pub refresh_hash: [u8; 32],
    pub is_revoked: bool,
    pub perms: PermMask,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    pub rotation_count: i32,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// Результат валидации сессии для refresh.
pub enum RefreshValidation {
    /// Сессия валидна, можно ротировать.
    Valid,
    /// Сессия скомпрометирована — надо revoke.
    Compromised,
    /// Сессия мертва (revoked/expired/не тот tenant/client) — просто ошибка.
    Dead(lib_auth::Error),
}

impl SessionRefreshCheck {
    /// Валидирует сессию против ожиданий.
    ///
    /// Возвращает `Compromised` при несовпадении секрета — вызывающий
    /// должен сделать revoke. Для остальных ошибок — `Dead(err)`.
    pub fn validate(
        &self,
        old_secret: &SessionSecret,
        expected: SessionExpectations,
    ) -> RefreshValidation {
        if self.tenant_id != expected.tenant_id {
            return RefreshValidation::Dead(
                lib_auth::errors::MatchingError::TenantIdNotMatching.into(),
            );
        }

        if self.client_id != expected.client_id {
            return RefreshValidation::Dead(
                lib_auth::errors::MatchingError::ClientIdNotMatching.into(),
            );
        }

        if self.user_id != expected.user_id {
            return RefreshValidation::Dead(
                lib_auth::errors::MatchingError::UserIdNotMatching.into(),
            );
        }

        if self.is_revoked {
            return RefreshValidation::Dead(lib_auth::errors::SessionError::Revoked.into());
        }

        if self.expires_at <= chrono::Utc::now() {
            return RefreshValidation::Dead(lib_auth::errors::SessionError::Expired.into());
        }

        if !old_secret.hash().ct_eq_bytes(&self.refresh_hash) {
            return RefreshValidation::Compromised;
        }

        RefreshValidation::Valid
    }
}

// =============================================================
// Полная строка
// =============================================================

#[derive(Debug, Clone, lib_sqlx::sqlx::FromRow, Repo)]
#[table("sessions")]
#[pk(tenant_id, id)]
pub struct DbSession {
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[db_type(SessionId)]
    pub id: uuid::Uuid,

    #[index]
    #[db_type(UserId)]
    pub user_id: Option<uuid::Uuid>,

    #[index]
    #[db_type(ClientId)]
    pub client_id: uuid::Uuid,

    #[sqlx_type("[u8; 32]")]
    pub refresh_hash: [u8; 32],

    #[index]
    #[db_type(Region, safe)]
    pub region: i16,

    #[db_type(TrustLevel, safe)]
    pub trust_level: i16,

    #[db_type(Flags)]
    pub flags: i32,

    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],

    pub rotation_count: i32,
    pub is_revoked: bool,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    pub last_activity: chrono::DateTime<chrono::Utc>,

    // нужен для hard-cap при refresh
    #[repo(audit)]
    pub created_at: chrono::DateTime<chrono::Utc>,
}

// =============================================================
// Проекция: refresh-check
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("sessions")]
#[repo(partial, domain(SessionRefreshCheck))]
#[pk(tenant_id, id)]
pub struct DbSessionRefreshCheck {
    #[domain]
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[domain]
    #[db_type(SessionId)]
    pub id: uuid::Uuid,

    #[domain]
    #[db_type(UserId)]
    pub user_id: Option<uuid::Uuid>,

    #[domain]
    #[index]
    #[db_type(ClientId)]
    pub client_id: uuid::Uuid,

    #[domain]
    #[sqlx_type("[u8; 32]")]
    pub refresh_hash: [u8; 32],

    #[domain]
    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],

    #[domain]
    pub is_revoked: bool,

    #[domain]
    pub expires_at: chrono::DateTime<chrono::Utc>,

    #[domain]
    pub rotation_count: i32,

    #[domain]
    pub created_at: chrono::DateTime<chrono::Utc>,
}

// =============================================================
// Проекция: refresh-update (точечный UPDATE)
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("sessions")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbSessionRefreshUpdate {
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[db_type(SessionId)]
    pub id: uuid::Uuid,

    #[sqlx_type("[u8; 32]")]
    pub refresh_hash: [u8; 32],

    #[sqlx_type("[u8; 16]")]
    #[db_type(PermMask)]
    pub perms: [u8; 16],

    pub rotation_count: i32,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    pub last_activity: chrono::DateTime<chrono::Utc>,
}

// =============================================================
// Проекция: revoke
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("sessions")]
#[repo(partial)]
#[pk(tenant_id, id)]
pub struct DbSessionRevoke {
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[db_type(SessionId)]
    pub id: uuid::Uuid,

    pub is_revoked: bool,

    #[sqlx_type("[u8; 32]")]
    pub refresh_hash: [u8; 32],
}

// =============================================================
// Проекция: query-by-user
// =============================================================

#[derive(Debug, Clone, sqlx::FromRow, Repo)]
#[table("sessions")]
#[repo(partial, domain(UserSessionRef))]
#[pk(tenant_id, id)]
pub struct DbSessionByUser {
    #[domain]
    #[db_type(TenantId)]
    pub tenant_id: i64,

    #[domain]
    #[db_type(SessionId)]
    pub id: uuid::Uuid,

    #[domain]
    #[index]
    #[db_type(UserId)]
    pub user_id: Option<uuid::Uuid>,

    #[domain]
    pub is_revoked: bool,
}
