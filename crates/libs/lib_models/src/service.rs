use lib_protocol::{define_enum_with_values, envelope::ServiceKind};

define_enum_with_values! {
    #[derive(Hash)]
    /// Типы сервисов для маршрутизации
    pub enum ServiceType {
        unknown_error: UnknownService
        repr: u16;

        /// 4KB - Управление соединением (аутентификация, heartbeat)
        Gateway = 0 => "gateway",
        /// 8KB - Сообщения чата
        Chat = 1 => "chat",
        /// 64KB - Файлы (большие данные)
        File = 2 => "file",
        /// 4KB - Уведомления
        Notification = 3 => "notification",
        /// 4KB - Статусы пользователей
        Presence = 4 => "presence",
        /// 1KB - Контроль голосового канала
        Sfu = 5 => "sfu",
    }
}

impl ServiceType {
    pub const fn kind(self) -> ServiceKind {
        ServiceKind::new(self as u16)
    }
}
