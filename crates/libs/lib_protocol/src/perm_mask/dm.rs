//! Права для личных сообщений
//! Биты 96-111

use super::PermMask;

// Константы смещения для этой секции
const OFFSET: u8 = 96;
const MASK: u128 = 0xFFFF << 96; // биты 96-111

/// Базовые права ЛС (биты 96-99)
#[repr(u8)]
pub enum DmBit {
    /// Отправлять личные сообщения
    Send = 96,
    /// Читать личные сообщения
    Read = 97,
    /// Удалять свои сообщения
    DeleteOwn = 98,
    /// Удалять чужие сообщения
    DeleteAny = 99,
}

/// Права на групповые ЛС (биты 100-103)
#[repr(u8)]
pub enum GroupBit {
    /// Создавать групповые чаты
    Create = 100,
    /// Добавлять участников
    AddMembers = 101,
    /// Удалять участников
    RemoveMembers = 102,
    /// Передавать права владельца
    TransferOwnership = 103,
}

/// Права на конфиденциальность (биты 104-107)
#[repr(u8)]
pub enum PrivacyBit {
    /// Видеть статус "онлайн"
    SeeOnline = 104,
    /// Видеть статус "печатает"
    SeeTyping = 105,
    /// Видеть статус прочтения
    SeeReadReceipts = 106,
    /// Отключать уведомления
    MuteNotifications = 107,
}

/// Права на медиа (биты 108-111)
#[repr(u8)]
pub enum MediaBit {
    /// Отправлять голосовые сообщения
    SendVoice = 108,
    /// Отправлять изображения
    SendImages = 109,
    /// Отправлять файлы
    SendFiles = 110,
    /// Использовать end-to-end шифрование
    UseE2EE = 111,
}

/// View для работы с правами личных сообщений (96-111)
pub struct DmView<'a>(&'a mut PermMask);

impl<'a> DmView<'a> {
    pub fn new(mask: &'a mut PermMask) -> Self {
        Self(mask)
    }
}

/// # Базовые права
impl<'a> DmView<'a> {
    /// Может отправлять ЛС
    pub fn can_send(&self) -> bool {
        self.0.has_bit(DmBit::Send as u8)
    }

    pub fn set_send(&mut self) {
        self.0.set_bit(DmBit::Send as u8);
    }

    /// Может читать ЛС
    pub fn can_read(&self) -> bool {
        self.0.has_bit(DmBit::Read as u8)
    }

    pub fn set_read(&mut self) {
        self.0.set_bit(DmBit::Read as u8);
    }

    /// Может удалять свои сообщения
    pub fn can_delete_own(&self) -> bool {
        self.0.has_bit(DmBit::DeleteOwn as u8)
    }

    pub fn set_delete_own(&mut self) {
        self.0.set_bit(DmBit::DeleteOwn as u8);
    }

    /// Может удалять чужие сообщения
    pub fn can_delete_any(&self) -> bool {
        self.0.has_bit(DmBit::DeleteAny as u8)
    }

    pub fn set_delete_any(&mut self) {
        self.0.set_bit(DmBit::DeleteAny as u8);
    }
}

/// # Групповые ЛС
impl<'a> DmView<'a> {
    /// Может создавать групповые чаты
    pub fn can_create_group(&self) -> bool {
        self.0.has_bit(GroupBit::Create as u8)
    }

    pub fn set_create_group(&mut self) {
        self.0.set_bit(GroupBit::Create as u8);
    }

    /// Может добавлять участников
    pub fn can_add_members(&self) -> bool {
        self.0.has_bit(GroupBit::AddMembers as u8)
    }

    pub fn set_add_members(&mut self) {
        self.0.set_bit(GroupBit::AddMembers as u8);
    }

    /// Может удалять участников
    pub fn can_remove_members(&self) -> bool {
        self.0.has_bit(GroupBit::RemoveMembers as u8)
    }

    pub fn set_remove_members(&mut self) {
        self.0.set_bit(GroupBit::RemoveMembers as u8);
    }

    /// Может передавать права владельца
    pub fn can_transfer_ownership(&self) -> bool {
        self.0.has_bit(GroupBit::TransferOwnership as u8)
    }

    pub fn set_transfer_ownership(&mut self) {
        self.0.set_bit(GroupBit::TransferOwnership as u8);
    }
}

/// # Конфиденциальность
impl<'a> DmView<'a> {
    /// Может видеть онлайн статус
    pub fn can_see_online(&self) -> bool {
        self.0.has_bit(PrivacyBit::SeeOnline as u8)
    }

    pub fn set_see_online(&mut self) {
        self.0.set_bit(PrivacyBit::SeeOnline as u8);
    }

    /// Может видеть статус печатает
    pub fn can_see_typing(&self) -> bool {
        self.0.has_bit(PrivacyBit::SeeTyping as u8)
    }

    pub fn set_see_typing(&mut self) {
        self.0.set_bit(PrivacyBit::SeeTyping as u8);
    }

    /// Может видеть статус прочтения
    pub fn can_see_read_receipts(&self) -> bool {
        self.0.has_bit(PrivacyBit::SeeReadReceipts as u8)
    }

    pub fn set_see_read_receipts(&mut self) {
        self.0.set_bit(PrivacyBit::SeeReadReceipts as u8);
    }

    /// Может отключать уведомления
    pub fn can_mute_notifications(&self) -> bool {
        self.0.has_bit(PrivacyBit::MuteNotifications as u8)
    }

    pub fn set_mute_notifications(&mut self) {
        self.0.set_bit(PrivacyBit::MuteNotifications as u8);
    }
}

/// # Медиа
impl<'a> DmView<'a> {
    /// Может отправлять голосовые сообщения
    pub fn can_send_voice(&self) -> bool {
        self.0.has_bit(MediaBit::SendVoice as u8)
    }

    pub fn set_send_voice(&mut self) {
        self.0.set_bit(MediaBit::SendVoice as u8);
    }

    /// Может отправлять изображения
    pub fn can_send_images(&self) -> bool {
        self.0.has_bit(MediaBit::SendImages as u8)
    }

    pub fn set_send_images(&mut self) {
        self.0.set_bit(MediaBit::SendImages as u8);
    }

    /// Может отправлять файлы
    pub fn can_send_files(&self) -> bool {
        self.0.has_bit(MediaBit::SendFiles as u8)
    }

    pub fn set_send_files(&mut self) {
        self.0.set_bit(MediaBit::SendFiles as u8);
    }

    /// Может использовать E2E шифрование
    pub fn can_use_e2ee(&self) -> bool {
        self.0.has_bit(MediaBit::UseE2EE as u8)
    }

    pub fn set_use_e2ee(&mut self) {
        self.0.set_bit(MediaBit::UseE2EE as u8);
    }
}

impl<'a> From<&'a mut PermMask> for DmView<'a> {
    fn from(mask: &'a mut PermMask) -> Self {
        Self::new(mask)
    }
}

/// Предопределенные комбинации прав для личных сообщений
pub mod roles {
    use super::*;

    /// Базовый пользователь ЛС
    pub const BASIC: u128 = (1 << DmBit::Send as u128)
        | (1 << DmBit::Read as u128)
        | (1 << DmBit::DeleteOwn as u128)
        | (1 << PrivacyBit::SeeOnline as u128)
        | (1 << PrivacyBit::SeeTyping as u128)
        | (1 << PrivacyBit::SeeReadReceipts as u128);

    /// Может отправлять медиа
    pub const MEDIA_USER: u128 =
        BASIC | (1 << MediaBit::SendVoice as u128) | (1 << MediaBit::SendImages as u128);

    /// Пользователь групповых чатов
    pub const GROUP_USER: u128 =
        MEDIA_USER | (1 << GroupBit::Create as u128) | (1 << GroupBit::AddMembers as u128);

    /// Администратор группы
    pub const GROUP_ADMIN: u128 = GROUP_USER
        | (1 << GroupBit::RemoveMembers as u128)
        | (1 << DmBit::DeleteAny as u128)
        | (1 << PrivacyBit::MuteNotifications as u128);

    /// Владелец группы
    pub const GROUP_OWNER: u128 = GROUP_ADMIN
        | (1 << GroupBit::TransferOwnership as u128)
        | (1 << MediaBit::SendFiles as u128);

    /// Приватный режим (E2EE)
    pub const PRIVATE: u128 = BASIC
        | (1 << MediaBit::UseE2EE as u128)
        | (1 << MediaBit::SendVoice as u128)
        | (1 << MediaBit::SendImages as u128)
        | (1 << MediaBit::SendFiles as u128);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dm_basic_bits() {
        let mut mask = PermMask::none();

        {
            let mut dm = DmView::new(&mut mask);
            dm.set_send();
            dm.set_read();
            dm.set_delete_own();
            dm.set_delete_any();
        }

        let dm = DmView::new(&mut mask);
        assert!(dm.can_send());
        assert!(dm.can_read());
        assert!(dm.can_delete_own());
        assert!(dm.can_delete_any());
    }

    #[test]
    fn test_group_bits() {
        let mut mask = PermMask::none();

        {
            let mut dm = DmView::new(&mut mask);
            dm.set_create_group();
            dm.set_add_members();
            dm.set_remove_members();
            dm.set_transfer_ownership();
        }

        let dm = DmView::new(&mut mask);
        assert!(dm.can_create_group());
        assert!(dm.can_add_members());
        assert!(dm.can_remove_members());
        assert!(dm.can_transfer_ownership());
    }

    #[test]
    fn test_privacy_bits() {
        let mut mask = PermMask::none();

        {
            let mut dm = DmView::new(&mut mask);
            dm.set_see_online();
            dm.set_see_typing();
            dm.set_see_read_receipts();
            dm.set_mute_notifications();
        }

        let dm = DmView::new(&mut mask);
        assert!(dm.can_see_online());
        assert!(dm.can_see_typing());
        assert!(dm.can_see_read_receipts());
        assert!(dm.can_mute_notifications());
    }

    #[test]
    fn test_media_bits() {
        let mut mask = PermMask::none();

        {
            let mut dm = DmView::new(&mut mask);
            dm.set_send_voice();
            dm.set_send_images();
            dm.set_send_files();
            dm.set_use_e2ee();
        }

        let dm = DmView::new(&mut mask);
        assert!(dm.can_send_voice());
        assert!(dm.can_send_images());
        assert!(dm.can_send_files());
        assert!(dm.can_use_e2ee());
    }

    #[test]
    fn test_dm_roles() {
        use roles::*;

        let basic = PermMask::from_bits(BASIC);
        let media_user = PermMask::from_bits(MEDIA_USER);
        let group_user = PermMask::from_bits(GROUP_USER);
        let group_admin = PermMask::from_bits(GROUP_ADMIN);
        let group_owner = PermMask::from_bits(GROUP_OWNER);
        let private = PermMask::from_bits(PRIVATE);

        // BASIC
        assert!(basic.has_bit(DmBit::Send as u8));
        assert!(basic.has_bit(PrivacyBit::SeeOnline as u8));
        assert!(!basic.has_bit(MediaBit::SendVoice as u8));

        // MEDIA_USER
        assert!(media_user.has_bit(MediaBit::SendVoice as u8));
        assert!(media_user.has_bit(MediaBit::SendImages as u8));
        assert!(!media_user.has_bit(GroupBit::Create as u8));

        // GROUP_USER
        assert!(group_user.has_bit(GroupBit::Create as u8));
        assert!(group_user.has_bit(GroupBit::AddMembers as u8));
        assert!(!group_user.has_bit(GroupBit::RemoveMembers as u8));

        // GROUP_ADMIN
        assert!(group_admin.has_bit(GroupBit::RemoveMembers as u8));
        assert!(group_admin.has_bit(DmBit::DeleteAny as u8));
        assert!(!group_admin.has_bit(GroupBit::TransferOwnership as u8));

        // GROUP_OWNER
        assert!(group_owner.has_bit(GroupBit::TransferOwnership as u8));
        assert!(group_owner.has_bit(MediaBit::SendFiles as u8));

        // PRIVATE
        assert!(private.has_bit(MediaBit::UseE2EE as u8));
        assert!(private.has_bit(MediaBit::SendVoice as u8));
        assert!(private.has_bit(MediaBit::SendFiles as u8));
        assert!(!private.has_bit(GroupBit::Create as u8));
    }

    #[test]
    fn test_dm_all_methods() {
        let mut mask = PermMask::none();
        let mut dm = DmView::new(&mut mask);

        // Проверяем все группы методов
        dm.set_send();
        assert!(dm.can_send());

        dm.set_create_group();
        assert!(dm.can_create_group());

        dm.set_see_online();
        assert!(dm.can_see_online());

        dm.set_send_voice();
        assert!(dm.can_send_voice());
    }

    #[test]
    fn test_dm_compatibility() {
        let mut mask = PermMask::none();
        let mut dm = DmView::new(&mut mask);

        // Проверяем комбинации прав
        dm.set_send();
        dm.set_create_group();
        dm.set_add_members();
        dm.set_send_voice();
        dm.set_use_e2ee();

        assert!(dm.can_send());
        assert!(dm.can_create_group());
        assert!(dm.can_add_members());
        assert!(dm.can_send_voice());
        assert!(dm.can_use_e2ee());
    }
}
