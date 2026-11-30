//! Auth-related UI state: login, registration, TOTP, profile.

use super::chat::ChatPreview;
use super::ui::NotificationItem;

#[derive(Clone, Debug)]
pub struct AuthState {
    pub logged_in: bool,
    pub login_email: String,
    pub login_password: String,
    pub login_error: Option<String>,
    pub totp_code: String,
    pub totp_error: Option<String>,
    pub reg_full_name: String,
    pub reg_username: String,
    pub reg_password: String,
    pub reg_accept_terms: bool,
    pub reg_error: Option<String>,
    pub loading_progress: f32,
    pub loading_step: usize,
    pub loading_status: String,
}

#[derive(Clone, Debug)]
pub struct UserProfile {
    pub full_name: String,
    pub username: String,
    pub role: String,
    pub initials: String,
    pub online: bool,
    pub audio_quality_kbps: u32,
    pub hw_accel: bool,
    pub notifications_enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct AuthStore {
    pub auth: AuthState,
    pub profile: UserProfile,
}

impl Default for AuthState {
    fn default() -> Self {
        Self {
            logged_in: false,
            login_email: "alex.design".into(),
            login_password: "••••••••••••".into(),
            login_error: None,
            totp_code: "482910".into(),
            totp_error: None,
            reg_full_name: "Алексей Смирнов".into(),
            reg_username: "@alex_dev".into(),
            reg_password: "•••••••••".into(),
            reg_accept_terms: true,
            reg_error: None,
            loading_progress: 0.0,
            loading_step: 0,
            loading_status: "Проверка учётной записи...".into(),
        }
    }
}

impl Default for UserProfile {
    fn default() -> Self {
        Self {
            full_name: "Алексей Смирнов".into(),
            username: "@alex_dev".into(),
            role: "Lead Designer".into(),
            initials: "АС".into(),
            online: true,
            audio_quality_kbps: 256,
            hw_accel: true,
            notifications_enabled: true,
        }
    }
}
