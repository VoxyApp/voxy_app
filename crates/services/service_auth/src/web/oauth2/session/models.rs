use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use lib_web::protocol::identifiers::{ClientId, SessionId, UserId};

use crate::models::auth::session::Session;

fn parse_user_agent(user_agent: &Option<String>) -> DeviceInfo {
    let ua_str = user_agent.as_deref().unwrap_or("");

    // Простой парсинг user-agent
    let (device_type, os, browser) =
        if ua_str.contains("iPhone") || ua_str.contains("iPad") || ua_str.contains("iPod") {
            ("mobile".to_string(), Some("iOS".to_string()), None)
        } else if ua_str.contains("Android") {
            ("mobile".to_string(), Some("Android".to_string()), None)
        } else if ua_str.contains("Windows") {
            ("desktop".to_string(), Some("Windows".to_string()), None)
        } else if ua_str.contains("Mac") {
            ("desktop".to_string(), Some("macOS".to_string()), None)
        } else if ua_str.contains("Linux") {
            ("desktop".to_string(), Some("Linux".to_string()), None)
        } else {
            ("unknown".to_string(), None, None)
        };

    DeviceInfo {
        device_type,
        os,
        browser,
        icon: "device_unknown",
        name: "Unknown Device".to_string(),
    }
}

// ==================== REQUEST MODELS ====================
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

// ==================== RESPONSE MODELS ====================
#[derive(Debug, Serialize)]
pub struct ListSessionsResponse {
    pub sessions: Vec<SessionInfo>,
    pub total: usize,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Debug, Serialize)]
pub struct ActivityResponse {
    pub days: u32,
    pub activity: Vec<SessionActivity>,
}

#[derive(Debug, Serialize)]
pub struct RevokeAllResponse {
    pub success: bool,
    pub revoked_count: usize,
    pub failed_count: usize,
    pub current_session_kept: bool,
}

#[derive(Debug, Serialize)]
pub struct RevokeSessionResponse {
    pub success: bool,
    pub session_id: SessionId,
    pub revoked_at: DateTime<Utc>,
}

// ==================== DOMAIN MODELS ====================
#[derive(Debug, Clone, Serialize)]
pub struct SessionInfo {
    pub id: SessionId,
    pub user_id: Option<UserId>,
    pub client_id: Option<ClientId>,

    // Device info
    pub device: DeviceInfo,
    pub ip_address: Option<String>,

    // Time info
    pub created_at: DateTime<Utc>,
    pub last_active: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,

    // Status
    pub is_current: bool,
    pub is_revoked: bool,

    // Permissions
    pub perms: u128,

    // Security
    pub rotation_count: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceInfo {
    pub device_type: String, // "desktop", "mobile", "tablet", etc
    pub os: Option<String>,
    pub browser: Option<String>,
    pub icon: &'static str,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionActivity {
    pub session_id: SessionId,
    pub last_activity: DateTime<Utc>,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
    pub device_info: DeviceInfo,
}

impl SessionInfo {
    pub fn from_model(session: Session, current_session_id: Option<SessionId>) -> Self {
        let device_info = parse_user_agent(&session.user_agent);

        Self {
            id: session.id,
            user_id: session.user_id,
            client_id: session.client_id,

            device: device_info,
            ip_address: session.ip_address,

            created_at: session.ctime,
            last_active: session.last_activity,
            expires_at: session.exp_time,

            is_current: Some(session.id) == current_session_id,
            is_revoked: session.is_revoked,

            perms: session.perms.as_u128(),

            rotation_count: session.rotation_count,
        }
    }
}
