//! Права для коллаборативных активностей
//! Биты 112-127

use super::PermMask;

// Константы смещения для этой секции
const OFFSET: u8 = 112;
const MASK: u128 = 0xFFFF << 112; // биты 112-127

/// Типы активностей (биты 112-115)
#[repr(u8)]
pub enum ActivityTypeBit {
    /// Создавать музыкальные сессии (совместное прослушивание)
    CreateMusic = 112,
    /// Создавать сессии просмотра видео
    CreateWatch = 113,
    /// Создавать игры
    CreateGame = 114,
    /// Создавать доски для рисования
    CreateWhiteboard = 115,
}

/// Базовые права активностей (биты 116-119)
#[repr(u8)]
pub enum ActivityBit {
    /// Присоединяться к активности
    Join = 116,
    /// Приглашать других
    Invite = 117,
    /// Покидать активность
    Leave = 118,
    /// Видеть список участников
    SeeMembers = 119,
}

/// Права управления (биты 120-123)
#[repr(u8)]
pub enum ManageBit {
    /// Начинать активность
    Start = 120,
    /// Приостанавливать
    Pause = 121,
    /// Завершать активность
    End = 122,
    /// Управлять очередью (для музыки/видео)
    ManageQueue = 123,
}

/// Права модерации (биты 124-127)
#[repr(u8)]
pub enum ModerationBit {
    /// Кикать участников
    KickMembers = 124,
    /// Заглушать участников
    MuteMembers = 125,
    /// Передавать управление
    TransferControl = 126,
    /// Записывать активность
    Record = 127,
}

/// View для работы с правами активностей (112-127)
pub struct ActivityView<'a>(&'a mut PermMask);

impl<'a> ActivityView<'a> {
    pub fn new(mask: &'a mut PermMask) -> Self {
        Self(mask)
    }
}

/// # Типы активностей
impl<'a> ActivityView<'a> {
    /// Может создавать музыкальные сессии
    pub fn can_create_music(&self) -> bool {
        self.0.has_bit(ActivityTypeBit::CreateMusic as u8)
    }

    pub fn set_create_music(&mut self) {
        self.0.set_bit(ActivityTypeBit::CreateMusic as u8);
    }

    /// Может создавать сессии просмотра
    pub fn can_create_watch(&self) -> bool {
        self.0.has_bit(ActivityTypeBit::CreateWatch as u8)
    }

    pub fn set_create_watch(&mut self) {
        self.0.set_bit(ActivityTypeBit::CreateWatch as u8);
    }

    /// Может создавать игры
    pub fn can_create_game(&self) -> bool {
        self.0.has_bit(ActivityTypeBit::CreateGame as u8)
    }

    pub fn set_create_game(&mut self) {
        self.0.set_bit(ActivityTypeBit::CreateGame as u8);
    }

    /// Может создавать доски для рисования
    pub fn can_create_whiteboard(&self) -> bool {
        self.0.has_bit(ActivityTypeBit::CreateWhiteboard as u8)
    }

    pub fn set_create_whiteboard(&mut self) {
        self.0.set_bit(ActivityTypeBit::CreateWhiteboard as u8);
    }
}

/// # Базовые права
impl<'a> ActivityView<'a> {
    /// Может присоединяться
    pub fn can_join(&self) -> bool {
        self.0.has_bit(ActivityBit::Join as u8)
    }

    pub fn set_join(&mut self) {
        self.0.set_bit(ActivityBit::Join as u8);
    }

    /// Может приглашать
    pub fn can_invite(&self) -> bool {
        self.0.has_bit(ActivityBit::Invite as u8)
    }

    pub fn set_invite(&mut self) {
        self.0.set_bit(ActivityBit::Invite as u8);
    }

    /// Может покидать
    pub fn can_leave(&self) -> bool {
        self.0.has_bit(ActivityBit::Leave as u8)
    }

    pub fn set_leave(&mut self) {
        self.0.set_bit(ActivityBit::Leave as u8);
    }

    /// Может видеть участников
    pub fn can_see_members(&self) -> bool {
        self.0.has_bit(ActivityBit::SeeMembers as u8)
    }

    pub fn set_see_members(&mut self) {
        self.0.set_bit(ActivityBit::SeeMembers as u8);
    }
}

/// # Управление
impl<'a> ActivityView<'a> {
    /// Может начинать
    pub fn can_start(&self) -> bool {
        self.0.has_bit(ManageBit::Start as u8)
    }

    pub fn set_start(&mut self) {
        self.0.set_bit(ManageBit::Start as u8);
    }

    /// Может приостанавливать
    pub fn can_pause(&self) -> bool {
        self.0.has_bit(ManageBit::Pause as u8)
    }

    pub fn set_pause(&mut self) {
        self.0.set_bit(ManageBit::Pause as u8);
    }

    /// Может завершать
    pub fn can_end(&self) -> bool {
        self.0.has_bit(ManageBit::End as u8)
    }

    pub fn set_end(&mut self) {
        self.0.set_bit(ManageBit::End as u8);
    }

    /// Может управлять очередью
    pub fn can_manage_queue(&self) -> bool {
        self.0.has_bit(ManageBit::ManageQueue as u8)
    }

    pub fn set_manage_queue(&mut self) {
        self.0.set_bit(ManageBit::ManageQueue as u8);
    }
}

/// # Модерация
impl<'a> ActivityView<'a> {
    /// Может кикать участников
    pub fn can_kick_members(&self) -> bool {
        self.0.has_bit(ModerationBit::KickMembers as u8)
    }

    pub fn set_kick_members(&mut self) {
        self.0.set_bit(ModerationBit::KickMembers as u8);
    }

    /// Может заглушать участников
    pub fn can_mute_members(&self) -> bool {
        self.0.has_bit(ModerationBit::MuteMembers as u8)
    }

    pub fn set_mute_members(&mut self) {
        self.0.set_bit(ModerationBit::MuteMembers as u8);
    }

    /// Может передавать управление
    pub fn can_transfer_control(&self) -> bool {
        self.0.has_bit(ModerationBit::TransferControl as u8)
    }

    pub fn set_transfer_control(&mut self) {
        self.0.set_bit(ModerationBit::TransferControl as u8);
    }

    /// Может записывать активность
    pub fn can_record(&self) -> bool {
        self.0.has_bit(ModerationBit::Record as u8)
    }

    pub fn set_record(&mut self) {
        self.0.set_bit(ModerationBit::Record as u8);
    }
}

impl<'a> From<&'a mut PermMask> for ActivityView<'a> {
    fn from(mask: &'a mut PermMask) -> Self {
        Self::new(mask)
    }
}

/// Предопределенные комбинации прав для активностей
pub mod roles {
    use super::*;

    /// Зритель (только смотреть)
    pub const VIEWER: u128 =
        (1 << ActivityBit::Join as u128) | (1 << ActivityBit::SeeMembers as u128);

    /// Участник
    pub const PARTICIPANT: u128 =
        VIEWER | (1 << ActivityBit::Invite as u128) | (1 << ActivityBit::Leave as u128);

    /// Ведущий (DJ для музыки)
    pub const HOST: u128 = PARTICIPANT
        | (1 << ManageBit::Start as u128)
        | (1 << ManageBit::Pause as u128)
        | (1 << ManageBit::ManageQueue as u128);

    /// Модератор активности
    pub const MODERATOR: u128 = HOST
        | (1 << ModerationBit::KickMembers as u128)
        | (1 << ModerationBit::MuteMembers as u128);

    /// Администратор активности
    pub const ADMIN: u128 = MODERATOR
        | (1 << ManageBit::End as u128)
        | (1 << ModerationBit::TransferControl as u128)
        | (1 << ModerationBit::Record as u128);

    /// Создатель (может создавать любые активности)
    pub const CREATOR: u128 = ADMIN
        | (1 << ActivityTypeBit::CreateMusic as u128)
        | (1 << ActivityTypeBit::CreateWatch as u128)
        | (1 << ActivityTypeBit::CreateGame as u128)
        | (1 << ActivityTypeBit::CreateWhiteboard as u128);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_activity_type_bits() {
        let mut mask = PermMask::none();

        {
            let mut activity = ActivityView::new(&mut mask);
            activity.set_create_music();
            activity.set_create_watch();
            activity.set_create_game();
            activity.set_create_whiteboard();
        }

        let activity = ActivityView::new(&mut mask);
        assert!(activity.can_create_music());
        assert!(activity.can_create_watch());
        assert!(activity.can_create_game());
        assert!(activity.can_create_whiteboard());
    }

    #[test]
    fn test_activity_basic_bits() {
        let mut mask = PermMask::none();

        {
            let mut activity = ActivityView::new(&mut mask);
            activity.set_join();
            activity.set_invite();
            activity.set_leave();
            activity.set_see_members();
        }

        let activity = ActivityView::new(&mut mask);
        assert!(activity.can_join());
        assert!(activity.can_invite());
        assert!(activity.can_leave());
        assert!(activity.can_see_members());
    }

    #[test]
    fn test_activity_manage_bits() {
        let mut mask = PermMask::none();

        {
            let mut activity = ActivityView::new(&mut mask);
            activity.set_start();
            activity.set_pause();
            activity.set_end();
            activity.set_manage_queue();
        }

        let activity = ActivityView::new(&mut mask);
        assert!(activity.can_start());
        assert!(activity.can_pause());
        assert!(activity.can_end());
        assert!(activity.can_manage_queue());
    }

    #[test]
    fn test_activity_moderation_bits() {
        let mut mask = PermMask::none();

        {
            let mut activity = ActivityView::new(&mut mask);
            activity.set_kick_members();
            activity.set_mute_members();
            activity.set_transfer_control();
            activity.set_record();
        }

        let activity = ActivityView::new(&mut mask);
        assert!(activity.can_kick_members());
        assert!(activity.can_mute_members());
        assert!(activity.can_transfer_control());
        assert!(activity.can_record());
    }

    #[test]
    fn test_activity_roles() {
        use roles::*;

        let viewer = PermMask::from_bits(VIEWER);
        let participant = PermMask::from_bits(PARTICIPANT);
        let host = PermMask::from_bits(HOST);
        let moderator = PermMask::from_bits(MODERATOR);
        let admin = PermMask::from_bits(ADMIN);
        let creator = PermMask::from_bits(CREATOR);

        // VIEWER
        assert!(viewer.has_bit(ActivityBit::Join as u8));
        assert!(viewer.has_bit(ActivityBit::SeeMembers as u8));
        assert!(!viewer.has_bit(ActivityBit::Invite as u8));

        // PARTICIPANT
        assert!(participant.has_bit(ActivityBit::Invite as u8));
        assert!(participant.has_bit(ActivityBit::Leave as u8));
        assert!(!participant.has_bit(ManageBit::Start as u8));

        // HOST
        assert!(host.has_bit(ManageBit::Start as u8));
        assert!(host.has_bit(ManageBit::ManageQueue as u8));
        assert!(!host.has_bit(ModerationBit::KickMembers as u8));

        // MODERATOR
        assert!(moderator.has_bit(ModerationBit::KickMembers as u8));
        assert!(moderator.has_bit(ModerationBit::MuteMembers as u8));
        assert!(!moderator.has_bit(ManageBit::End as u8));

        // ADMIN
        assert!(admin.has_bit(ManageBit::End as u8));
        assert!(admin.has_bit(ModerationBit::Record as u8));
        assert!(!admin.has_bit(ActivityTypeBit::CreateMusic as u8));

        // CREATOR
        assert!(creator.has_bit(ActivityTypeBit::CreateMusic as u8));
        assert!(creator.has_bit(ActivityTypeBit::CreateWatch as u8));
        assert!(creator.has_bit(ActivityTypeBit::CreateGame as u8));
        assert!(creator.has_bit(ActivityTypeBit::CreateWhiteboard as u8));
    }

    #[test]
    fn test_activity_all_methods() {
        let mut mask = PermMask::none();
        let mut activity = ActivityView::new(&mut mask);

        // Проверяем все группы методов
        activity.set_create_music();
        assert!(activity.can_create_music());

        activity.set_join();
        assert!(activity.can_join());

        activity.set_start();
        assert!(activity.can_start());

        activity.set_kick_members();
        assert!(activity.can_kick_members());
    }

    #[test]
    fn test_activity_compatibility() {
        let mut mask = PermMask::none();
        let mut activity = ActivityView::new(&mut mask);

        // Проверяем комбинации прав
        activity.set_create_watch();
        activity.set_join();
        activity.set_invite();
        activity.set_start();
        activity.set_pause();
        activity.set_manage_queue();

        assert!(activity.can_create_watch());
        assert!(activity.can_join());
        assert!(activity.can_invite());
        assert!(activity.can_start());
        assert!(activity.can_pause());
        assert!(activity.can_manage_queue());
    }
}
