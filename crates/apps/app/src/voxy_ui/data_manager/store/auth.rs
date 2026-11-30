//! Auth-related UI state: login, registration, TOTP, profile.
//!
//! Re-exports the canonical types from `data::types` so that all modules
//! use a single definition.

pub use crate::voxy_ui::data::types::{AuthState, UserProfile};

/// Auth sub-store — owns `auth` and `profile` slices of the former god-object.
#[derive(Clone, Debug, Default)]
pub struct AuthStore {
    pub auth: AuthState,
    pub profile: UserProfile,
}

impl AuthStore {
    pub fn try_login(&mut self) -> bool {
        if self.auth.login_email.trim().is_empty() {
            self.auth.login_error = Some("Введите email или имя пользователя".into());
            return false;
        }
        if self.auth.login_password.is_empty() {
            self.auth.login_error = Some("Введите пароль".into());
            return false;
        }
        self.auth.login_error = None;
        self.auth.totp_error = None;
        true
    }

    pub fn try_verify_totp(&mut self) -> bool {
        let digits: String = self
            .auth
            .totp_code
            .chars()
            .filter(|c| c.is_ascii_digit())
            .collect();
        if digits.len() < 6 {
            self.auth.totp_error = Some("Введите 6-значный код TOTP".into());
            return false;
        }
        self.auth.totp_error = None;
        self.auth.loading_progress = 0.0;
        self.auth.loading_step = 0;
        self.auth.loading_status = "Проверка учётной записи...".into();
        true
    }

    pub fn try_register(&mut self) -> bool {
        if self.auth.reg_full_name.trim().is_empty() {
            self.auth.reg_error = Some("Укажите имя и фамилию".into());
            return false;
        }
        if self.auth.reg_username.trim().is_empty() {
            self.auth.reg_error = Some("Укажите username".into());
            return false;
        }
        if !self.auth.reg_accept_terms {
            self.auth.reg_error = Some("Необходимо принять условия сервиса".into());
            return false;
        }
        self.auth.reg_error = None;
        self.profile.full_name = self.auth.reg_full_name.trim().to_string();
        let uname = self.auth.reg_username.trim();
        self.profile.username = if uname.starts_with('@') {
            uname.to_string()
        } else {
            format!("@{uname}")
        };
        self.profile.initials = self
            .profile
            .full_name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        self.auth.loading_progress = 0.0;
        self.auth.loading_step = 0;
        self.auth.loading_status = "Создание профиля...".into();
        true
    }
}
