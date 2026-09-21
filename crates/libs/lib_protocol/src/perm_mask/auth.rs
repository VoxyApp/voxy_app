//! Права для сервера авторизации
//! Биты 0-15

use super::PermMask;

// Константы смещения
const OFFSET: u8 = 0;
const MASK: u128 = 0xFFFF; // первые 16 бит

/// # Базовые права (биты 0-3)
///
/// Права, связанные с регистрацией и входом в систему
#[repr(u8)]
pub enum AuthBit {
    /// Может регистрироваться
    Register = 0,
    /// Может логиниться
    Login = 1,
    /// Может использовать refresh token
    RefreshToken = 2,
    /// Может выходить из аккаунта
    Logout = 3,
}

/// # Управление сессиями (биты 4-7)
///
/// Права для просмотра и завершения сессий
#[repr(u8)]
pub enum SessionBit {
    /// Видеть свои сессии
    ViewSessions = 4,
    /// Завершать сессии
    TerminateSession = 5,
    /// Завершать ВСЕ сессии
    TerminateAllSessions = 6,
    /// Использовать "запомнить меня"
    PersistentSession = 7,
}

/// # Безопасность (биты 8-11)
///
/// Права на управление 2FA, паролем и email
#[repr(u8)]
pub enum SecurityBit {
    /// Включать 2FA
    Enable2FA = 8,
    /// Отключать 2FA
    Disable2FA = 9,
    /// Менять пароль
    ChangePassword = 10,
    /// Менять email
    ChangeEmail = 11,
}

/// # Управление аккаунтом (биты 12-15)
///
/// Права на удаление аккаунта и управление API ключами
#[repr(u8)]
pub enum AccountBit {
    /// Удалять аккаунт
    DeleteAccount = 12,
    /// Экспортировать данные
    ExportData = 13,
    /// Создавать API ключи
    CreateApiKeys = 14,
    /// Управлять API ключами
    ManageApiKeys = 15,
}

/// View для работы с правами авторизации (0-15)
pub struct AuthView<'a>(&'a mut PermMask);

// Конструкторы
impl<'a> AuthView<'a> {
    pub fn new(mask: &'a mut PermMask) -> Self {
        Self(mask)
    }
}

// === Базовые права ===
impl<'a> AuthView<'a> {
    pub fn can_register(&self) -> bool {
        self.0.has_bit(AuthBit::Register as u8)
    }

    pub fn set_register(&mut self) {
        self.0.set_bit(AuthBit::Register as u8);
    }

    pub fn can_login(&self) -> bool {
        self.0.has_bit(AuthBit::Login as u8)
    }

    pub fn set_login(&mut self) {
        self.0.set_bit(AuthBit::Login as u8);
    }

    pub fn can_refresh_token(&self) -> bool {
        self.0.has_bit(AuthBit::RefreshToken as u8)
    }

    pub fn set_refresh_token(&mut self) {
        self.0.set_bit(AuthBit::RefreshToken as u8);
    }

    pub fn can_logout(&self) -> bool {
        self.0.has_bit(AuthBit::Logout as u8)
    }
}

// === Сессии ===
impl<'a> AuthView<'a> {
    pub fn can_view_sessions(&self) -> bool {
        self.0.has_bit(SessionBit::ViewSessions as u8)
    }

    pub fn set_view_sessions(&mut self) {
        self.0.set_bit(SessionBit::ViewSessions as u8);
    }

    pub fn can_terminate_session(&self) -> bool {
        self.0.has_bit(SessionBit::TerminateSession as u8)
    }

    pub fn can_terminate_all_sessions(&self) -> bool {
        self.0.has_bit(SessionBit::TerminateAllSessions as u8)
    }

    pub fn set_terminate_all_sessions(&mut self) {
        self.0.set_bit(SessionBit::TerminateAllSessions as u8);
    }

    pub fn can_persistent_session(&self) -> bool {
        self.0.has_bit(SessionBit::PersistentSession as u8)
    }
}

// === Безопасность ===
impl<'a> AuthView<'a> {
    pub fn can_enable_2fa(&self) -> bool {
        self.0.has_bit(SecurityBit::Enable2FA as u8)
    }

    pub fn set_enable_2fa(&mut self) {
        self.0.set_bit(SecurityBit::Enable2FA as u8);
    }

    pub fn can_disable_2fa(&self) -> bool {
        self.0.has_bit(SecurityBit::Disable2FA as u8)
    }

    pub fn can_change_password(&self) -> bool {
        self.0.has_bit(SecurityBit::ChangePassword as u8)
    }

    pub fn set_change_password(&mut self) {
        self.0.set_bit(SecurityBit::ChangePassword as u8);
    }

    pub fn can_change_email(&self) -> bool {
        self.0.has_bit(SecurityBit::ChangeEmail as u8)
    }
}

impl<'a> AuthView<'a> {
    // === Управление аккаунтом ===
    pub fn can_delete_account(&self) -> bool {
        self.0.has_bit(AccountBit::DeleteAccount as u8)
    }

    pub fn can_export_data(&self) -> bool {
        self.0.has_bit(AccountBit::ExportData as u8)
    }

    pub fn set_export_data(&mut self) {
        self.0.set_bit(AccountBit::ExportData as u8);
    }

    pub fn can_create_api_keys(&self) -> bool {
        self.0.has_bit(AccountBit::CreateApiKeys as u8)
    }

    pub fn set_create_api_keys(&mut self) {
        self.0.set_bit(AccountBit::CreateApiKeys as u8);
    }

    pub fn can_manage_api_keys(&self) -> bool {
        self.0.has_bit(AccountBit::ManageApiKeys as u8)
    }
}

impl<'a> From<&'a mut PermMask> for AuthView<'a> {
    fn from(mask: &'a mut PermMask) -> Self {
        Self::new(mask)
    }
}

/// Предопределенные комбинации прав
pub mod roles {
    use super::*;

    /// Обычный пользователь
    pub const USER: u128 = (1 << AuthBit::Register as u128)
        | (1 << AuthBit::Login as u128)
        | (1 << AuthBit::RefreshToken as u128)
        | (1 << AuthBit::Logout as u128)
        | (1 << SessionBit::ViewSessions as u128)
        | (1 << SessionBit::TerminateSession as u128);

    /// Пользователь с 2FA
    pub const USER_2FA: u128 =
        USER | (1 << SecurityBit::Enable2FA as u128) | (1 << SecurityBit::Disable2FA as u128);

    /// Администратор аккаунтов
    pub const ACCOUNT_ADMIN: u128 = USER_2FA
        | (1 << AccountBit::DeleteAccount as u128)
        | (1 << AccountBit::ExportData as u128)
        | (1 << SessionBit::TerminateAllSessions as u128);

    /// Разработчик (с API ключами)
    pub const DEVELOPER: u128 = USER_2FA
        | (1 << AccountBit::CreateApiKeys as u128)
        | (1 << AccountBit::ManageApiKeys as u128);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_auth_bits() {
        let mut mask = PermMask::none();

        {
            let mut auth = AuthView::new(&mut mask);
            auth.set_register();
            auth.set_login();
            auth.set_refresh_token();
            auth.set_view_sessions();
            auth.set_terminate_all_sessions();
            auth.set_enable_2fa();
            auth.set_change_password();
            auth.set_export_data();
            auth.set_create_api_keys();
        }

        // Проверяем установленные биты
        assert!(mask.has_bit(AuthBit::Register as u8));
        assert!(mask.has_bit(AuthBit::Login as u8));
        assert!(mask.has_bit(AuthBit::RefreshToken as u8));
        assert!(mask.has_bit(SessionBit::ViewSessions as u8));
        assert!(mask.has_bit(SessionBit::TerminateAllSessions as u8));
        assert!(mask.has_bit(SecurityBit::Enable2FA as u8));
        assert!(mask.has_bit(SecurityBit::ChangePassword as u8));
        assert!(mask.has_bit(AccountBit::ExportData as u8));
        assert!(mask.has_bit(AccountBit::CreateApiKeys as u8));

        // Проверяем через view
        let auth = AuthView::new(&mut mask);
        assert!(auth.can_register());
        assert!(auth.can_login());
        assert!(auth.can_refresh_token());
        assert!(auth.can_view_sessions());
        assert!(auth.can_terminate_all_sessions());
        assert!(auth.can_enable_2fa());
        assert!(auth.can_change_password());
        assert!(auth.can_export_data());
        assert!(auth.can_create_api_keys());
    }

    #[test]
    fn test_auth_roles() {
        use roles::*;

        let user_mask = PermMask::from_bits(USER);
        let admin_mask = PermMask::from_bits(ACCOUNT_ADMIN);
        let dev_mask = PermMask::from_bits(DEVELOPER);

        // USER должен иметь базовые права
        assert!(user_mask.has_bit(AuthBit::Register as u8));
        assert!(user_mask.has_bit(AuthBit::Login as u8));
        assert!(user_mask.has_bit(SessionBit::ViewSessions as u8));
        assert!(!user_mask.has_bit(AccountBit::DeleteAccount as u8));

        // ADMIN должен иметь расширенные права
        assert!(admin_mask.has_bit(AccountBit::DeleteAccount as u8));
        assert!(admin_mask.has_bit(AccountBit::ExportData as u8));
        assert!(admin_mask.has_bit(SessionBit::TerminateAllSessions as u8));

        // DEVELOPER должен иметь права на API ключи
        assert!(dev_mask.has_bit(AccountBit::CreateApiKeys as u8));
        assert!(dev_mask.has_bit(AccountBit::ManageApiKeys as u8));
    }
}
