//! Права для управления серверами/гильдиями
//! Биты 32-47

use super::PermMask;

// Константы смещения для этой секции
const OFFSET: u8 = 32;
const MASK: u128 = 0xFFFF << 32; // биты 32-47

/// Базовые права сервера (биты 32-35)
#[repr(u8)]
pub enum ServerBit {
    /// Просматривать сервер
    View = 32,
    /// Присоединяться к серверу
    Join = 33,
    /// Приглашать пользователей
    Invite = 34,
    /// Создавать приглашения
    CreateInvite = 35,
}

/// Права управления сервером (биты 36-39)
#[repr(u8)]
pub enum ManageBit {
    /// Изменять название сервера
    ChangeName = 36,
    /// Изменять иконку сервера
    ChangeIcon = 37,
    /// Изменять баннер сервера
    ChangeBanner = 38,
    /// Изменять описание
    ChangeDescription = 39,
}

/// Права модерации (биты 40-43)
#[repr(u8)]
pub enum ModerationBit {
    /// Кикать участников
    KickMembers = 40,
    /// Банить участников
    BanMembers = 41,
    /// Разбанивать
    UnbanMembers = 42,
    /// Просматривать логи аудита
    ViewAuditLog = 43,
}

/// Права управления ролями (биты 44-47)
#[repr(u8)]
pub enum RoleBit {
    /// Создавать роли
    CreateRoles = 44,
    /// Изменять роли
    EditRoles = 45,
    /// Удалять роли
    DeleteRoles = 46,
    /// Назначать роли
    AssignRoles = 47,
}

/// View для работы с правами сервера (32-47)
pub struct ServerView<'a>(&'a mut PermMask);

impl<'a> ServerView<'a> {
    pub fn new(mask: &'a mut PermMask) -> Self {
        Self(mask)
    }
}

/// # Базовые права
impl<'a> ServerView<'a> {
    /// Может просматривать сервер
    pub fn can_view(&self) -> bool {
        self.0.has_bit(ServerBit::View as u8)
    }

    pub fn set_view(&mut self) {
        self.0.set_bit(ServerBit::View as u8);
    }

    /// Может присоединяться к серверу
    pub fn can_join(&self) -> bool {
        self.0.has_bit(ServerBit::Join as u8)
    }

    pub fn set_join(&mut self) {
        self.0.set_bit(ServerBit::Join as u8);
    }

    /// Может приглашать пользователей
    pub fn can_invite(&self) -> bool {
        self.0.has_bit(ServerBit::Invite as u8)
    }

    pub fn set_invite(&mut self) {
        self.0.set_bit(ServerBit::Invite as u8);
    }

    /// Может создавать приглашения
    pub fn can_create_invite(&self) -> bool {
        self.0.has_bit(ServerBit::CreateInvite as u8)
    }

    pub fn set_create_invite(&mut self) {
        self.0.set_bit(ServerBit::CreateInvite as u8);
    }
}

/// # Управление сервером
impl<'a> ServerView<'a> {
    /// Менять название сервера
    pub fn can_change_name(&self) -> bool {
        self.0.has_bit(ManageBit::ChangeName as u8)
    }

    pub fn set_change_name(&mut self) {
        self.0.set_bit(ManageBit::ChangeName as u8);
    }

    /// Менять иконку сервера
    pub fn can_change_icon(&self) -> bool {
        self.0.has_bit(ManageBit::ChangeIcon as u8)
    }

    pub fn set_change_icon(&mut self) {
        self.0.set_bit(ManageBit::ChangeIcon as u8);
    }

    /// Менять баннер сервера
    pub fn can_change_banner(&self) -> bool {
        self.0.has_bit(ManageBit::ChangeBanner as u8)
    }

    pub fn set_change_banner(&mut self) {
        self.0.set_bit(ManageBit::ChangeBanner as u8);
    }

    /// Менять описание сервера
    pub fn can_change_description(&self) -> bool {
        self.0.has_bit(ManageBit::ChangeDescription as u8)
    }

    pub fn set_change_description(&mut self) {
        self.0.set_bit(ManageBit::ChangeDescription as u8);
    }
}

/// # Модерация
impl<'a> ServerView<'a> {
    /// Кикать участников
    pub fn can_kick_members(&self) -> bool {
        self.0.has_bit(ModerationBit::KickMembers as u8)
    }

    pub fn set_kick_members(&mut self) {
        self.0.set_bit(ModerationBit::KickMembers as u8);
    }

    /// Банить участников
    pub fn can_ban_members(&self) -> bool {
        self.0.has_bit(ModerationBit::BanMembers as u8)
    }

    pub fn set_ban_members(&mut self) {
        self.0.set_bit(ModerationBit::BanMembers as u8);
    }

    /// Разбанивать участников
    pub fn can_unban_members(&self) -> bool {
        self.0.has_bit(ModerationBit::UnbanMembers as u8)
    }

    pub fn set_unban_members(&mut self) {
        self.0.set_bit(ModerationBit::UnbanMembers as u8);
    }

    /// Просматривать логи аудита
    pub fn can_view_audit_log(&self) -> bool {
        self.0.has_bit(ModerationBit::ViewAuditLog as u8)
    }

    pub fn set_view_audit_log(&mut self) {
        self.0.set_bit(ModerationBit::ViewAuditLog as u8);
    }
}

/// # Управление ролями
impl<'a> ServerView<'a> {
    /// Создавать роли
    pub fn can_create_roles(&self) -> bool {
        self.0.has_bit(RoleBit::CreateRoles as u8)
    }

    pub fn set_create_roles(&mut self) {
        self.0.set_bit(RoleBit::CreateRoles as u8);
    }

    /// Изменять роли
    pub fn can_edit_roles(&self) -> bool {
        self.0.has_bit(RoleBit::EditRoles as u8)
    }

    pub fn set_edit_roles(&mut self) {
        self.0.set_bit(RoleBit::EditRoles as u8);
    }

    /// Удалять роли
    pub fn can_delete_roles(&self) -> bool {
        self.0.has_bit(RoleBit::DeleteRoles as u8)
    }

    pub fn set_delete_roles(&mut self) {
        self.0.set_bit(RoleBit::DeleteRoles as u8);
    }

    /// Назначать роли участникам
    pub fn can_assign_roles(&self) -> bool {
        self.0.has_bit(RoleBit::AssignRoles as u8)
    }

    pub fn set_assign_roles(&mut self) {
        self.0.set_bit(RoleBit::AssignRoles as u8);
    }
}

impl<'a> From<&'a mut PermMask> for ServerView<'a> {
    fn from(mask: &'a mut PermMask) -> Self {
        Self::new(mask)
    }
}

/// Предопределенные комбинации прав для сервера
pub mod roles {
    use super::*;

    /// Обычный участник
    pub const MEMBER: u128 = (1 << ServerBit::View as u128) | (1 << ServerBit::Join as u128);

    /// Участник с правом приглашать
    pub const INVITER: u128 =
        MEMBER | (1 << ServerBit::Invite as u128) | (1 << ServerBit::CreateInvite as u128);

    /// Модератор
    pub const MODERATOR: u128 = INVITER
        | (1 << ModerationBit::KickMembers as u128)
        | (1 << ModerationBit::ViewAuditLog as u128);

    /// Администратор
    pub const ADMIN: u128 = MODERATOR
        | (1 << ModerationBit::BanMembers as u128)
        | (1 << ModerationBit::UnbanMembers as u128)
        | (1 << ManageBit::ChangeName as u128)
        | (1 << ManageBit::ChangeIcon as u128);

    /// Владелец сервера
    pub const OWNER: u128 = ADMIN
        | (1 << ManageBit::ChangeBanner as u128)
        | (1 << ManageBit::ChangeDescription as u128)
        | (1 << RoleBit::CreateRoles as u128)
        | (1 << RoleBit::EditRoles as u128)
        | (1 << RoleBit::DeleteRoles as u128)
        | (1 << RoleBit::AssignRoles as u128);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_server_basic_bits() {
        let mut mask = PermMask::none();

        {
            let mut server = ServerView::new(&mut mask);
            server.set_view();
            server.set_join();
            server.set_invite();
            server.set_create_invite();
        }

        assert!(mask.has_bit(ServerBit::View as u8));
        assert!(mask.has_bit(ServerBit::Join as u8));
        assert!(mask.has_bit(ServerBit::Invite as u8));
        assert!(mask.has_bit(ServerBit::CreateInvite as u8));
    }

    #[test]
    fn test_server_manage_bits() {
        let mut mask = PermMask::none();

        {
            let mut server = ServerView::new(&mut mask);
            server.set_change_name();
            server.set_change_icon();
            server.set_change_banner();
            server.set_change_description();
        }

        assert!(mask.has_bit(ManageBit::ChangeName as u8));
        assert!(mask.has_bit(ManageBit::ChangeIcon as u8));
        assert!(mask.has_bit(ManageBit::ChangeBanner as u8));
        assert!(mask.has_bit(ManageBit::ChangeDescription as u8));
    }

    #[test]
    fn test_server_moderation_bits() {
        let mut mask = PermMask::none();

        {
            let mut server = ServerView::new(&mut mask);
            server.set_kick_members();
            server.set_ban_members();
            server.set_unban_members();
            server.set_view_audit_log();
        }

        assert!(mask.has_bit(ModerationBit::KickMembers as u8));
        assert!(mask.has_bit(ModerationBit::BanMembers as u8));
        assert!(mask.has_bit(ModerationBit::UnbanMembers as u8));
        assert!(mask.has_bit(ModerationBit::ViewAuditLog as u8));
    }

    #[test]
    fn test_server_role_bits() {
        let mut mask = PermMask::none();

        {
            let mut server = ServerView::new(&mut mask);
            server.set_create_roles();
            server.set_edit_roles();
            server.set_delete_roles();
            server.set_assign_roles();
        }

        assert!(mask.has_bit(RoleBit::CreateRoles as u8));
        assert!(mask.has_bit(RoleBit::EditRoles as u8));
        assert!(mask.has_bit(RoleBit::DeleteRoles as u8));
        assert!(mask.has_bit(RoleBit::AssignRoles as u8));
    }

    #[test]
    fn test_server_roles() {
        use roles::*;

        let member = PermMask::from_bits(MEMBER);
        let moderator = PermMask::from_bits(MODERATOR);
        let admin = PermMask::from_bits(ADMIN);
        let owner = PermMask::from_bits(OWNER);

        // MEMBER
        assert!(member.has_bit(ServerBit::View as u8));
        assert!(!member.has_bit(ModerationBit::KickMembers as u8));

        // MODERATOR
        assert!(moderator.has_bit(ModerationBit::KickMembers as u8));
        assert!(moderator.has_bit(ServerBit::Invite as u8));
        assert!(!moderator.has_bit(ModerationBit::BanMembers as u8));

        // ADMIN
        assert!(admin.has_bit(ModerationBit::BanMembers as u8));
        assert!(admin.has_bit(ManageBit::ChangeName as u8));
        assert!(!admin.has_bit(RoleBit::CreateRoles as u8));

        // OWNER
        assert!(owner.has_bit(RoleBit::CreateRoles as u8));
        assert!(owner.has_bit(ManageBit::ChangeBanner as u8));
    }

    #[test]
    fn test_server_view_methods() {
        let mut mask = PermMask::none();

        // Проверяем все методы view
        let mut server = ServerView::new(&mut mask);

        server.set_view();
        assert!(server.can_view());

        server.set_join();
        assert!(server.can_join());

        server.set_kick_members();
        assert!(server.can_kick_members());

        server.set_create_roles();
        assert!(server.can_create_roles());
    }
}
