//! Права для управления каналами и категориями
//! Биты 48-63

use super::PermMask;

// Константы смещения для этой секции
const OFFSET: u8 = 48;
const MASK: u128 = 0xFFFF << 48; // биты 48-63

/// Типы каналов (биты 48-51)
#[repr(u8)]
pub enum ChannelTypeBit {
    /// Может создавать текстовые каналы
    CreateText = 48,
    /// Может создавать голосовые каналы
    CreateVoice = 49,
    /// Может создавать новостные каналы
    CreateAnnouncement = 50,
    /// Может создавать магазинные каналы
    CreateStore = 51,
}

/// Базовые права каналов (биты 52-55)
#[repr(u8)]
pub enum ChannelBit {
    /// Просматривать канал
    View = 52,
    /// Читать историю сообщений
    ReadHistory = 53,
    /// Отправлять сообщения
    SendMessages = 54,
    /// Отправлять голосовые сообщения
    SendVoiceMessages = 55,
}

/// Права управления каналами (биты 56-59)
#[repr(u8)]
pub enum ManageBit {
    /// Переименовывать канал
    Rename = 56,
    /// Менять тему канала
    ChangeTopic = 57,
    /// Менять скорость сообщений (slowmode)
    ChangeSlowmode = 58,
    /// Удалять канал
    Delete = 59,
}

/// Права категорий (биты 60-63)
#[repr(u8)]
pub enum CategoryBit {
    /// Создавать категории
    Create = 60,
    /// Переименовывать категории
    Rename = 61,
    /// Перемещать каналы между категориями
    MoveChannels = 62,
    /// Удалять категории
    Delete = 63,
}

/// View для работы с правами каналов (48-63)
pub struct ChannelView<'a>(&'a mut PermMask);

impl<'a> ChannelView<'a> {
    pub fn new(mask: &'a mut PermMask) -> Self {
        Self(mask)
    }
}

/// # Типы каналов
impl<'a> ChannelView<'a> {
    /// Может создавать текстовые каналы
    pub fn can_create_text(&self) -> bool {
        self.0.has_bit(ChannelTypeBit::CreateText as u8)
    }

    pub fn set_create_text(&mut self) {
        self.0.set_bit(ChannelTypeBit::CreateText as u8);
    }

    /// Может создавать голосовые каналы
    pub fn can_create_voice(&self) -> bool {
        self.0.has_bit(ChannelTypeBit::CreateVoice as u8)
    }

    pub fn set_create_voice(&mut self) {
        self.0.set_bit(ChannelTypeBit::CreateVoice as u8);
    }

    /// Может создавать новостные каналы
    pub fn can_create_announcement(&self) -> bool {
        self.0.has_bit(ChannelTypeBit::CreateAnnouncement as u8)
    }

    pub fn set_create_announcement(&mut self) {
        self.0.set_bit(ChannelTypeBit::CreateAnnouncement as u8);
    }

    /// Может создавать магазинные каналы
    pub fn can_create_store(&self) -> bool {
        self.0.has_bit(ChannelTypeBit::CreateStore as u8)
    }

    pub fn set_create_store(&mut self) {
        self.0.set_bit(ChannelTypeBit::CreateStore as u8);
    }
}

/// # Базовые права
impl<'a> ChannelView<'a> {
    /// Может просматривать канал
    pub fn can_view(&self) -> bool {
        self.0.has_bit(ChannelBit::View as u8)
    }

    pub fn set_view(&mut self) {
        self.0.set_bit(ChannelBit::View as u8);
    }

    /// Может читать историю
    pub fn can_read_history(&self) -> bool {
        self.0.has_bit(ChannelBit::ReadHistory as u8)
    }

    pub fn set_read_history(&mut self) {
        self.0.set_bit(ChannelBit::ReadHistory as u8);
    }

    /// Может отправлять сообщения
    pub fn can_send_messages(&self) -> bool {
        self.0.has_bit(ChannelBit::SendMessages as u8)
    }

    pub fn set_send_messages(&mut self) {
        self.0.set_bit(ChannelBit::SendMessages as u8);
    }

    /// Может отправлять голосовые сообщения
    pub fn can_send_voice_messages(&self) -> bool {
        self.0.has_bit(ChannelBit::SendVoiceMessages as u8)
    }

    pub fn set_send_voice_messages(&mut self) {
        self.0.set_bit(ChannelBit::SendVoiceMessages as u8);
    }
}

/// # Управление каналами
impl<'a> ChannelView<'a> {
    /// Может переименовывать канал
    pub fn can_rename(&self) -> bool {
        self.0.has_bit(ManageBit::Rename as u8)
    }

    pub fn set_rename(&mut self) {
        self.0.set_bit(ManageBit::Rename as u8);
    }

    /// Может менять тему канала
    pub fn can_change_topic(&self) -> bool {
        self.0.has_bit(ManageBit::ChangeTopic as u8)
    }

    pub fn set_change_topic(&mut self) {
        self.0.set_bit(ManageBit::ChangeTopic as u8);
    }

    /// Может менять slowmode
    pub fn can_change_slowmode(&self) -> bool {
        self.0.has_bit(ManageBit::ChangeSlowmode as u8)
    }

    pub fn set_change_slowmode(&mut self) {
        self.0.set_bit(ManageBit::ChangeSlowmode as u8);
    }

    /// Может удалять канал
    pub fn can_delete(&self) -> bool {
        self.0.has_bit(ManageBit::Delete as u8)
    }

    pub fn set_delete(&mut self) {
        self.0.set_bit(ManageBit::Delete as u8);
    }
}

/// # Категории
impl<'a> ChannelView<'a> {
    /// Может создавать категории
    pub fn can_create_category(&self) -> bool {
        self.0.has_bit(CategoryBit::Create as u8)
    }

    pub fn set_create_category(&mut self) {
        self.0.set_bit(CategoryBit::Create as u8);
    }

    /// Может переименовывать категории
    pub fn can_rename_category(&self) -> bool {
        self.0.has_bit(CategoryBit::Rename as u8)
    }

    pub fn set_rename_category(&mut self) {
        self.0.set_bit(CategoryBit::Rename as u8);
    }

    /// Может перемещать каналы между категориями
    pub fn can_move_channels(&self) -> bool {
        self.0.has_bit(CategoryBit::MoveChannels as u8)
    }

    pub fn set_move_channels(&mut self) {
        self.0.set_bit(CategoryBit::MoveChannels as u8);
    }

    /// Может удалять категории
    pub fn can_delete_category(&self) -> bool {
        self.0.has_bit(CategoryBit::Delete as u8)
    }

    pub fn set_delete_category(&mut self) {
        self.0.set_bit(CategoryBit::Delete as u8);
    }
}

impl<'a> From<&'a mut PermMask> for ChannelView<'a> {
    fn from(mask: &'a mut PermMask) -> Self {
        Self::new(mask)
    }
}

/// Предопределенные комбинации прав для каналов
pub mod roles {
    use super::*;

    /// Читатель (только просмотр)
    pub const READER: u128 =
        (1 << ChannelBit::View as u128) | (1 << ChannelBit::ReadHistory as u128);

    /// Участник (может писать)
    pub const MEMBER: u128 = READER | (1 << ChannelBit::SendMessages as u128);

    /// Голосовой участник
    pub const VOICE_MEMBER: u128 = MEMBER | (1 << ChannelBit::SendVoiceMessages as u128);

    /// Менеджер каналов
    pub const MANAGER: u128 = VOICE_MEMBER
        | (1 << ManageBit::Rename as u128)
        | (1 << ManageBit::ChangeTopic as u128)
        | (1 << ManageBit::ChangeSlowmode as u128);

    /// Администратор каналов
    pub const ADMIN: u128 = MANAGER
        | (1 << ChannelTypeBit::CreateText as u128)
        | (1 << ChannelTypeBit::CreateVoice as u128)
        | (1 << ManageBit::Delete as u128)
        | (1 << CategoryBit::Create as u128)
        | (1 << CategoryBit::MoveChannels as u128);

    /// Владелец каналов (полный контроль)
    pub const OWNER: u128 = ADMIN
        | (1 << ChannelTypeBit::CreateAnnouncement as u128)
        | (1 << ChannelTypeBit::CreateStore as u128)
        | (1 << CategoryBit::Delete as u128);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_channel_type_bits() {
        let mut mask = PermMask::none();

        {
            let mut channel = ChannelView::new(&mut mask);
            channel.set_create_text();
            channel.set_create_voice();
            channel.set_create_announcement();
            channel.set_create_store();
        }

        let channel = ChannelView::new(&mut mask);
        assert!(channel.can_create_text());
        assert!(channel.can_create_voice());
        assert!(channel.can_create_announcement());
        assert!(channel.can_create_store());
    }

    #[test]
    fn test_channel_basic_bits() {
        let mut mask = PermMask::none();

        {
            let mut channel = ChannelView::new(&mut mask);
            channel.set_view();
            channel.set_read_history();
            channel.set_send_messages();
            channel.set_send_voice_messages();
        }

        let channel = ChannelView::new(&mut mask);
        assert!(channel.can_view());
        assert!(channel.can_read_history());
        assert!(channel.can_send_messages());
        assert!(channel.can_send_voice_messages());
    }

    #[test]
    fn test_channel_manage_bits() {
        let mut mask = PermMask::none();

        {
            let mut channel = ChannelView::new(&mut mask);
            channel.set_rename();
            channel.set_change_topic();
            channel.set_change_slowmode();
            channel.set_delete();
        }

        let channel = ChannelView::new(&mut mask);
        assert!(channel.can_rename());
        assert!(channel.can_change_topic());
        assert!(channel.can_change_slowmode());
        assert!(channel.can_delete());
    }

    #[test]
    fn test_category_bits() {
        let mut mask = PermMask::none();

        {
            let mut channel = ChannelView::new(&mut mask);
            channel.set_create_category();
            channel.set_rename_category();
            channel.set_move_channels();
            channel.set_delete_category();
        }

        let channel = ChannelView::new(&mut mask);
        assert!(channel.can_create_category());
        assert!(channel.can_rename_category());
        assert!(channel.can_move_channels());
        assert!(channel.can_delete_category());
    }

    #[test]
    fn test_channel_roles() {
        use roles::*;

        let reader = PermMask::from_bits(READER);
        let member = PermMask::from_bits(MEMBER);
        let voice_member = PermMask::from_bits(VOICE_MEMBER);
        let manager = PermMask::from_bits(MANAGER);
        let admin = PermMask::from_bits(ADMIN);
        let owner = PermMask::from_bits(OWNER);

        // READER
        assert!(reader.has_bit(ChannelBit::View as u8));
        assert!(reader.has_bit(ChannelBit::ReadHistory as u8));
        assert!(!reader.has_bit(ChannelBit::SendMessages as u8));

        // MEMBER
        assert!(member.has_bit(ChannelBit::SendMessages as u8));
        assert!(!member.has_bit(ChannelBit::SendVoiceMessages as u8));

        // VOICE_MEMBER
        assert!(voice_member.has_bit(ChannelBit::SendVoiceMessages as u8));
        assert!(!voice_member.has_bit(ManageBit::Rename as u8));

        // MANAGER
        assert!(manager.has_bit(ManageBit::Rename as u8));
        assert!(manager.has_bit(ManageBit::ChangeTopic as u8));
        assert!(!manager.has_bit(ChannelTypeBit::CreateText as u8));

        // ADMIN
        assert!(admin.has_bit(ChannelTypeBit::CreateText as u8));
        assert!(admin.has_bit(ChannelTypeBit::CreateVoice as u8));
        assert!(admin.has_bit(CategoryBit::Create as u8));
        assert!(!admin.has_bit(ChannelTypeBit::CreateAnnouncement as u8));

        // OWNER
        assert!(owner.has_bit(ChannelTypeBit::CreateAnnouncement as u8));
        assert!(owner.has_bit(ChannelTypeBit::CreateStore as u8));
        assert!(owner.has_bit(CategoryBit::Delete as u8));
    }

    #[test]
    fn test_channel_all_methods() {
        let mut mask = PermMask::none();
        let mut channel = ChannelView::new(&mut mask);

        // Проверяем все методы в одном view
        channel.set_create_text();
        assert!(channel.can_create_text());

        channel.set_view();
        assert!(channel.can_view());

        channel.set_rename();
        assert!(channel.can_rename());

        channel.set_create_category();
        assert!(channel.can_create_category());
    }
}
