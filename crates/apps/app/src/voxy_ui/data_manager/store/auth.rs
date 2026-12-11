//! Auth-related UI state: login, registration, TOTP, profile.
//!
//! Re-exports the canonical types from `data::types` so that all modules
//! use a single definition.

pub use crate::voxy_ui::data::types::{AuthState, UserProfile};

use std::cell::Cell;
use std::hash::{Hash, Hasher};

use rustc_hash::FxHasher;

/// Auth sub-store — owns `auth` and `profile` slices of the former god-object.
#[derive(Clone, Debug, Default)]
pub struct AuthStore {
    pub auth: AuthState,
    pub profile: UserProfile,
    /// Ленивый кэш подписи имени пользователя: `(len, as_ptr, hash)`.
    /// Инвалидируется при смене строки `profile.username`.
    pub cached_username_sig: Cell<(usize, usize, u32)>,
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

    /// Лениво вычисляет `FxHasher` от `profile.username`; кэш инвалидируется при
    /// изменении `(len, as_ptr)` строки (см. [`Self::cached_username_sig`]).
    pub fn username_hash(&self) -> u32 {
        let username = &self.profile.username;
        let sig = (username.len(), username.as_ptr() as usize);
        let cached = self.cached_username_sig.get();
        if cached.0 == sig.0 && cached.1 == sig.1 {
            return cached.2;
        }
        let mut hasher = FxHasher::default();
        username.hash(&mut hasher);
        let hash = (hasher.finish() as u32).rotate_left(11);
        self.cached_username_sig.set((sig.0, sig.1, hash));
        hash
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
        self.cached_username_sig.set((0, 0, 0));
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
