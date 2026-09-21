//! Права для текстового чата
//! Биты 64-79

use super::PermMask;

// Константы смещения для этой секции
const OFFSET: u8 = 64;
const MASK: u128 = 0xFFFF << 64; // биты 64-79

/// Базовые права сообщений (биты 64-67)
#[repr(u8)]
pub enum MessageBit {
    /// Отправлять сообщения
    Send = 64,
    /// Редактировать свои сообщения
    EditOwn = 65,
    /// Удалять свои сообщения
    DeleteOwn = 66,
    /// Удалять чужие сообщения
    DeleteAny = 67,
}

/// Права на форматирование (биты 68-71)
#[repr(u8)]
pub enum FormatBit {
    /// Использовать Markdown
    Markdown = 68,
    /// Отправлять эмбеды/ссылки
    EmbedLinks = 69,
    /// Прикреплять файлы
    AttachFiles = 70,
    /// Использовать кастомные эмодзи
    CustomEmoji = 71,
}

/// Права на взаимодействие (биты 72-75)
#[repr(u8)]
pub enum InteractionBit {
    /// Добавлять реакции
    AddReactions = 72,
    /// Использовать внешние реакции
    ExternalReactions = 73,
    /// Упоминать @everyone/@here
    MentionEveryone = 74,
    /// Упоминать роли
    MentionRoles = 75,
}

/// Права модерации чата (биты 76-79)
#[repr(u8)]
pub enum ModerationBit {
    /// Закреплять сообщения
    PinMessages = 76,
    /// Создавать опросы
    CreatePolls = 77,
    /// Очищать историю
    ClearHistory = 78,
    /// Медленный режим (slowmode)
    ManageSlowmode = 79,
}

/// View для работы с правами чата (64-79)
pub struct ChatView<'a>(&'a mut PermMask);

impl<'a> ChatView<'a> {
    pub fn new(mask: &'a mut PermMask) -> Self {
        Self(mask)
    }
}

/// # Сообщения
impl<'a> ChatView<'a> {
    /// Может отправлять сообщения
    pub fn can_send(&self) -> bool {
        self.0.has_bit(MessageBit::Send as u8)
    }

    pub fn set_send(&mut self) {
        self.0.set_bit(MessageBit::Send as u8);
    }

    /// Может редактировать свои сообщения
    pub fn can_edit_own(&self) -> bool {
        self.0.has_bit(MessageBit::EditOwn as u8)
    }

    pub fn set_edit_own(&mut self) {
        self.0.set_bit(MessageBit::EditOwn as u8);
    }

    /// Может удалять свои сообщения
    pub fn can_delete_own(&self) -> bool {
        self.0.has_bit(MessageBit::DeleteOwn as u8)
    }

    pub fn set_delete_own(&mut self) {
        self.0.set_bit(MessageBit::DeleteOwn as u8);
    }

    /// Может удалять чужие сообщения
    pub fn can_delete_any(&self) -> bool {
        self.0.has_bit(MessageBit::DeleteAny as u8)
    }

    pub fn set_delete_any(&mut self) {
        self.0.set_bit(MessageBit::DeleteAny as u8);
    }
}

/// # Форматирование
impl<'a> ChatView<'a> {
    /// Может использовать Markdown
    pub fn can_use_markdown(&self) -> bool {
        self.0.has_bit(FormatBit::Markdown as u8)
    }

    pub fn set_use_markdown(&mut self) {
        self.0.set_bit(FormatBit::Markdown as u8);
    }

    /// Может отправлять эмбеды
    pub fn can_embed_links(&self) -> bool {
        self.0.has_bit(FormatBit::EmbedLinks as u8)
    }

    pub fn set_embed_links(&mut self) {
        self.0.set_bit(FormatBit::EmbedLinks as u8);
    }

    /// Может прикреплять файлы
    pub fn can_attach_files(&self) -> bool {
        self.0.has_bit(FormatBit::AttachFiles as u8)
    }

    pub fn set_attach_files(&mut self) {
        self.0.set_bit(FormatBit::AttachFiles as u8);
    }

    /// Может использовать кастомные эмодзи
    pub fn can_use_custom_emoji(&self) -> bool {
        self.0.has_bit(FormatBit::CustomEmoji as u8)
    }

    pub fn set_use_custom_emoji(&mut self) {
        self.0.set_bit(FormatBit::CustomEmoji as u8);
    }
}

/// # Взаимодействие
impl<'a> ChatView<'a> {
    /// Может добавлять реакции
    pub fn can_add_reactions(&self) -> bool {
        self.0.has_bit(InteractionBit::AddReactions as u8)
    }

    pub fn set_add_reactions(&mut self) {
        self.0.set_bit(InteractionBit::AddReactions as u8);
    }

    /// Может использовать внешние реакции
    pub fn can_use_external_reactions(&self) -> bool {
        self.0.has_bit(InteractionBit::ExternalReactions as u8)
    }

    pub fn set_use_external_reactions(&mut self) {
        self.0.set_bit(InteractionBit::ExternalReactions as u8);
    }

    /// Может упоминать @everyone
    pub fn can_mention_everyone(&self) -> bool {
        self.0.has_bit(InteractionBit::MentionEveryone as u8)
    }

    pub fn set_mention_everyone(&mut self) {
        self.0.set_bit(InteractionBit::MentionEveryone as u8);
    }

    /// Может упоминать роли
    pub fn can_mention_roles(&self) -> bool {
        self.0.has_bit(InteractionBit::MentionRoles as u8)
    }

    pub fn set_mention_roles(&mut self) {
        self.0.set_bit(InteractionBit::MentionRoles as u8);
    }
}

/// # Модерация
impl<'a> ChatView<'a> {
    /// Может закреплять сообщения
    pub fn can_pin_messages(&self) -> bool {
        self.0.has_bit(ModerationBit::PinMessages as u8)
    }

    pub fn set_pin_messages(&mut self) {
        self.0.set_bit(ModerationBit::PinMessages as u8);
    }

    /// Может создавать опросы
    pub fn can_create_polls(&self) -> bool {
        self.0.has_bit(ModerationBit::CreatePolls as u8)
    }

    pub fn set_create_polls(&mut self) {
        self.0.set_bit(ModerationBit::CreatePolls as u8);
    }

    /// Может очищать историю
    pub fn can_clear_history(&self) -> bool {
        self.0.has_bit(ModerationBit::ClearHistory as u8)
    }

    pub fn set_clear_history(&mut self) {
        self.0.set_bit(ModerationBit::ClearHistory as u8);
    }

    /// Может управлять slowmode
    pub fn can_manage_slowmode(&self) -> bool {
        self.0.has_bit(ModerationBit::ManageSlowmode as u8)
    }

    pub fn set_manage_slowmode(&mut self) {
        self.0.set_bit(ModerationBit::ManageSlowmode as u8);
    }
}

impl<'a> From<&'a mut PermMask> for ChatView<'a> {
    fn from(mask: &'a mut PermMask) -> Self {
        Self::new(mask)
    }
}

/// Предопределенные комбинации прав для чата
pub mod roles {
    use super::*;

    /// Читатель (только читать)
    pub const READER: u128 = 0; // нет прав на отправку

    /// Обычный пользователь
    pub const USER: u128 = (1 << MessageBit::Send as u128)
        | (1 << MessageBit::EditOwn as u128)
        | (1 << MessageBit::DeleteOwn as u128)
        | (1 << FormatBit::Markdown as u128)
        | (1 << InteractionBit::AddReactions as u128);

    /// Пользователь с расширенными возможностями
    pub const POWER_USER: u128 = USER
        | (1 << FormatBit::EmbedLinks as u128)
        | (1 << FormatBit::AttachFiles as u128)
        | (1 << FormatBit::CustomEmoji as u128);

    /// Модератор чата
    pub const MODERATOR: u128 = POWER_USER
        | (1 << MessageBit::DeleteAny as u128)
        | (1 << ModerationBit::PinMessages as u128)
        | (1 << ModerationBit::ClearHistory as u128)
        | (1 << InteractionBit::MentionEveryone as u128)
        | (1 << InteractionBit::MentionRoles as u128);

    /// Администратор чата
    pub const ADMIN: u128 = MODERATOR
        | (1 << ModerationBit::CreatePolls as u128)
        | (1 << ModerationBit::ManageSlowmode as u128)
        | (1 << InteractionBit::ExternalReactions as u128);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_message_bits() {
        let mut mask = PermMask::none();

        {
            let mut chat = ChatView::new(&mut mask);
            chat.set_send();
            chat.set_edit_own();
            chat.set_delete_own();
            chat.set_delete_any();
        }

        let chat = ChatView::new(&mut mask);
        assert!(chat.can_send());
        assert!(chat.can_edit_own());
        assert!(chat.can_delete_own());
        assert!(chat.can_delete_any());
    }

    #[test]
    fn test_format_bits() {
        let mut mask = PermMask::none();

        {
            let mut chat = ChatView::new(&mut mask);
            chat.set_use_markdown();
            chat.set_embed_links();
            chat.set_attach_files();
            chat.set_use_custom_emoji();
        }

        let chat = ChatView::new(&mut mask);
        assert!(chat.can_use_markdown());
        assert!(chat.can_embed_links());
        assert!(chat.can_attach_files());
        assert!(chat.can_use_custom_emoji());
    }

    #[test]
    fn test_interaction_bits() {
        let mut mask = PermMask::none();

        {
            let mut chat = ChatView::new(&mut mask);
            chat.set_add_reactions();
            chat.set_use_external_reactions();
            chat.set_mention_everyone();
            chat.set_mention_roles();
        }

        let chat = ChatView::new(&mut mask);
        assert!(chat.can_add_reactions());
        assert!(chat.can_use_external_reactions());
        assert!(chat.can_mention_everyone());
        assert!(chat.can_mention_roles());
    }

    #[test]
    fn test_moderation_bits() {
        let mut mask = PermMask::none();

        {
            let mut chat = ChatView::new(&mut mask);
            chat.set_pin_messages();
            chat.set_create_polls();
            chat.set_clear_history();
            chat.set_manage_slowmode();
        }

        let chat = ChatView::new(&mut mask);
        assert!(chat.can_pin_messages());
        assert!(chat.can_create_polls());
        assert!(chat.can_clear_history());
        assert!(chat.can_manage_slowmode());
    }

    #[test]
    fn test_chat_roles() {
        use roles::*;

        let user = PermMask::from_bits(USER);
        let power_user = PermMask::from_bits(POWER_USER);
        let moderator = PermMask::from_bits(MODERATOR);
        let admin = PermMask::from_bits(ADMIN);

        // USER
        assert!(user.has_bit(MessageBit::Send as u8));
        assert!(user.has_bit(MessageBit::EditOwn as u8));
        assert!(!user.has_bit(FormatBit::AttachFiles as u8));
        assert!(!user.has_bit(MessageBit::DeleteAny as u8));

        // POWER_USER
        assert!(power_user.has_bit(FormatBit::AttachFiles as u8));
        assert!(power_user.has_bit(FormatBit::CustomEmoji as u8));
        assert!(!power_user.has_bit(MessageBit::DeleteAny as u8));

        // MODERATOR
        assert!(moderator.has_bit(MessageBit::DeleteAny as u8));
        assert!(moderator.has_bit(ModerationBit::PinMessages as u8));
        assert!(moderator.has_bit(InteractionBit::MentionEveryone as u8));
        assert!(!moderator.has_bit(ModerationBit::CreatePolls as u8));

        // ADMIN
        assert!(admin.has_bit(ModerationBit::CreatePolls as u8));
        assert!(admin.has_bit(ModerationBit::ManageSlowmode as u8));
        assert!(admin.has_bit(InteractionBit::ExternalReactions as u8));
    }

    #[test]
    fn test_chat_all_methods() {
        let mut mask = PermMask::none();
        let mut chat = ChatView::new(&mut mask);

        // Проверяем все группы методов
        chat.set_send();
        assert!(chat.can_send());

        chat.set_use_markdown();
        assert!(chat.can_use_markdown());

        chat.set_add_reactions();
        assert!(chat.can_add_reactions());

        chat.set_pin_messages();
        assert!(chat.can_pin_messages());
    }
}
