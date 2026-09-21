//! Права на управление аккаунтом пользователя
//! Биты 16-31

use super::PermMask;

// Константы смещения для этой секции
const OFFSET: u8 = 16;
const MASK: u128 = 0xFFFF << 16; // биты 16-31

/// Права на изменение профиля (биты 16-19)
#[repr(u8)]
pub enum ProfileBit {
    /// Менять username
    ChangeUsername = 16,
    /// Менять аватар
    ChangeAvatar = 17,
    /// Менять статус
    ChangeStatus = 18,
    /// Менять bio/about
    ChangeBio = 19,
}

/// Права на приватность (биты 20-23)
#[repr(u8)]
pub enum PrivacyBit {
    /// Кто может писать в ЛС (0 - все, 1 - друзья, 2 - никто)
    DirectMessageLevel = 20, // требует 2 бита!
    /// Кто может видеть онлайн статус
    OnlineVisibility = 22, // требует 2 бита!
    /// Скрывать аккаунт от поиска
    HideFromSearch = 24,
}

/// Права на уведомления (биты 25-27)
#[repr(u8)]
pub enum NotificationBit {
    /// Включить звуки
    SoundEnabled = 25,
    /// Включить push-уведомления
    PushEnabled = 26,
    /// Включить email-уведомления
    EmailEnabled = 27,
}

/// Права на тему/оформление (биты 28-31)
#[repr(u8)]
pub enum ThemeBit {
    /// Менять тему
    ChangeTheme = 28,
    /// Кастомные цвета
    CustomColors = 29,
    /// Анимированный аватар
    AnimatedAvatar = 30,
    /// Баннер профиля
    ProfileBanner = 31,
}

/// View для работы с правами аккаунта (16-31)
pub struct AccountView<'a>(&'a mut PermMask);

impl<'a> AccountView<'a> {
    pub fn new(mask: &'a mut PermMask) -> Self {
        Self(mask)
    }
}

/// # Профиль
impl<'a> AccountView<'a> {
    /// Может менять username
    pub fn can_change_username(&self) -> bool {
        self.0.has_bit(ProfileBit::ChangeUsername as u8)
    }

    pub fn set_change_username(&mut self) {
        self.0.set_bit(ProfileBit::ChangeUsername as u8);
    }

    /// Может менять аватар
    pub fn can_change_avatar(&self) -> bool {
        self.0.has_bit(ProfileBit::ChangeAvatar as u8)
    }

    pub fn set_change_avatar(&mut self) {
        self.0.set_bit(ProfileBit::ChangeAvatar as u8);
    }

    /// Может менять статус
    pub fn can_change_status(&self) -> bool {
        self.0.has_bit(ProfileBit::ChangeStatus as u8)
    }

    pub fn set_change_status(&mut self) {
        self.0.set_bit(ProfileBit::ChangeStatus as u8);
    }

    /// Может менять bio
    pub fn can_change_bio(&self) -> bool {
        self.0.has_bit(ProfileBit::ChangeBio as u8)
    }

    pub fn set_change_bio(&mut self) {
        self.0.set_bit(ProfileBit::ChangeBio as u8);
    }
}

/// # Приватность
impl<'a> AccountView<'a> {
    /// Уровень доступа для ЛС (0-2)
    pub fn dm_level(&self) -> u8 {
        let bits = ((self.0.to_bits() >> 20) & 0b11) as u8;
        bits
    }

    pub fn set_dm_level(&mut self, level: u8) {
        let level = (level & 0b11) as u128; // только 2 бита
        let mut mask = self.0 .0; // теперь просто u128!
        mask = (mask & !(0b11 << 20)) | (level << 20);
        self.0 .0 = mask; // просто присваиваем u128
    }

    pub fn set_online_visibility(&mut self, level: u8) {
        let level = (level & 0b11) as u128;
        let mut mask = self.0 .0;
        mask = (mask & !(0b11 << 22)) | (level << 22);
        self.0 .0 = mask;
    }

    /// Видимость онлайн статуса (0-2)
    pub fn online_visibility(&self) -> u8 {
        let bits = ((self.0.to_bits() >> 22) & 0b11) as u8;
        bits
    }

    /// Скрыт от поиска
    pub fn is_hidden_from_search(&self) -> bool {
        self.0.has_bit(PrivacyBit::HideFromSearch as u8)
    }

    pub fn set_hidden_from_search(&mut self, hidden: bool) {
        if hidden {
            self.0.set_bit(PrivacyBit::HideFromSearch as u8);
        } else {
            self.0.clear_bit(PrivacyBit::HideFromSearch as u8);
        }
    }
}

/// # Уведомления
impl<'a> AccountView<'a> {
    pub fn sound_enabled(&self) -> bool {
        self.0.has_bit(NotificationBit::SoundEnabled as u8)
    }

    pub fn set_sound_enabled(&mut self, enabled: bool) {
        if enabled {
            self.0.set_bit(NotificationBit::SoundEnabled as u8);
        } else {
            self.0.clear_bit(NotificationBit::SoundEnabled as u8);
        }
    }

    pub fn push_enabled(&self) -> bool {
        self.0.has_bit(NotificationBit::PushEnabled as u8)
    }

    pub fn set_push_enabled(&mut self, enabled: bool) {
        if enabled {
            self.0.set_bit(NotificationBit::PushEnabled as u8);
        } else {
            self.0.clear_bit(NotificationBit::PushEnabled as u8);
        }
    }

    pub fn email_enabled(&self) -> bool {
        self.0.has_bit(NotificationBit::EmailEnabled as u8)
    }

    pub fn set_email_enabled(&mut self, enabled: bool) {
        if enabled {
            self.0.set_bit(NotificationBit::EmailEnabled as u8);
        } else {
            self.0.clear_bit(NotificationBit::EmailEnabled as u8);
        }
    }
}

/// # Оформление
impl<'a> AccountView<'a> {
    pub fn can_change_theme(&self) -> bool {
        self.0.has_bit(ThemeBit::ChangeTheme as u8)
    }

    pub fn set_change_theme(&mut self) {
        self.0.set_bit(ThemeBit::ChangeTheme as u8);
    }

    pub fn can_custom_colors(&self) -> bool {
        self.0.has_bit(ThemeBit::CustomColors as u8)
    }

    pub fn set_custom_colors(&mut self) {
        self.0.set_bit(ThemeBit::CustomColors as u8);
    }

    pub fn has_animated_avatar(&self) -> bool {
        self.0.has_bit(ThemeBit::AnimatedAvatar as u8)
    }

    pub fn set_animated_avatar(&mut self) {
        self.0.set_bit(ThemeBit::AnimatedAvatar as u8);
    }

    pub fn has_profile_banner(&self) -> bool {
        self.0.has_bit(ThemeBit::ProfileBanner as u8)
    }

    pub fn set_profile_banner(&mut self) {
        self.0.set_bit(ThemeBit::ProfileBanner as u8);
    }
}

impl<'a> From<&'a mut PermMask> for AccountView<'a> {
    fn from(mask: &'a mut PermMask) -> Self {
        Self::new(mask)
    }
}

/// Предопределенные комбинации прав аккаунта
pub mod roles {
    use super::*;

    /// Базовый пользователь
    pub const BASIC: u128 = (1 << ProfileBit::ChangeStatus as u128)
        | (1 << ProfileBit::ChangeBio as u128)
        | (1 << NotificationBit::SoundEnabled as u128)
        | (1 << NotificationBit::PushEnabled as u128);

    /// Пользователь с кастомизацией
    pub const CUSTOMIZER: u128 =
        BASIC | (1 << ProfileBit::ChangeAvatar as u128) | (1 << ThemeBit::ChangeTheme as u128);

    /// Премиум пользователь
    pub const PREMIUM: u128 = CUSTOMIZER
        | (1 << ProfileBit::ChangeUsername as u128)
        | (1 << ThemeBit::AnimatedAvatar as u128)
        | (1 << ThemeBit::ProfileBanner as u128)
        | (1 << ThemeBit::CustomColors as u128);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_profile_bits() {
        let mut mask = PermMask::none();

        {
            let mut account = AccountView::new(&mut mask);
            account.set_change_username();
            account.set_change_avatar();
            account.set_change_status();
            account.set_change_bio();
        }

        assert!(mask.has_bit(ProfileBit::ChangeUsername as u8));
        assert!(mask.has_bit(ProfileBit::ChangeAvatar as u8));
        assert!(mask.has_bit(ProfileBit::ChangeStatus as u8));
        assert!(mask.has_bit(ProfileBit::ChangeBio as u8));
    }

    #[test]
    fn test_privacy_bits() {
        let mut mask = PermMask::none();

        // Устанавливаем значения
        {
            let mut account = AccountView::new(&mut mask);
            account.set_dm_level(2);
            account.set_online_visibility(1);
            account.set_hidden_from_search(true);
        }

        // Проверяем через маску напрямую
        assert_eq!(((mask.to_bits() >> 20) & 0b11), 2);
        assert_eq!(((mask.to_bits() >> 22) & 0b11), 1);
        assert!(mask.has_bit(PrivacyBit::HideFromSearch as u8));

        // Или создаем новый view для проверки
        let account = AccountView::new(&mut mask);
        assert_eq!(account.dm_level(), 2);
        assert_eq!(account.online_visibility(), 1);
        assert!(account.is_hidden_from_search());
    }

    #[test]
    fn test_notification_bits() {
        let mut mask = PermMask::none();

        {
            let mut account = AccountView::new(&mut mask);
            account.set_sound_enabled(true);
            account.set_push_enabled(true);
            account.set_email_enabled(false);
        }

        let account = AccountView::new(&mut mask);
        assert!(account.sound_enabled());
        assert!(account.push_enabled());
        assert!(!account.email_enabled());
    }

    #[test]
    fn test_theme_bits() {
        let mut mask = PermMask::none();

        {
            let mut account = AccountView::new(&mut mask);
            account.set_change_theme();
            account.set_custom_colors();
            account.set_animated_avatar();
            account.set_profile_banner();
        }

        let account = AccountView::new(&mut mask);
        assert!(account.can_change_theme());
        assert!(account.can_custom_colors());
        assert!(account.has_animated_avatar());
        assert!(account.has_profile_banner());
    }

    #[test]
    fn test_roles() {
        use roles::*;

        let basic = PermMask::from_bits(BASIC);
        let premium = PermMask::from_bits(PREMIUM);

        assert!(basic.has_bit(ProfileBit::ChangeStatus as u8));
        assert!(!basic.has_bit(ProfileBit::ChangeUsername as u8));

        assert!(premium.has_bit(ProfileBit::ChangeUsername as u8));
        assert!(premium.has_bit(ThemeBit::AnimatedAvatar as u8));
    }

    // Дополнительный тест для проверки границ
    #[test]
    fn test_privacy_levels_bounds() {
        let mut mask = PermMask::none();
        let mut account = AccountView::new(&mut mask);

        // Должны обрезаться до 2 бит
        account.set_dm_level(5); // 5 = 0b101, должно стать 0b01 = 1
        assert_eq!(account.dm_level(), 1);

        account.set_online_visibility(3); // 3 = 0b11, нормально
        assert_eq!(account.online_visibility(), 3);

        account.set_online_visibility(4); // 4 = 0b100, должно стать 0b00 = 0
        assert_eq!(account.online_visibility(), 0);
    }
}
