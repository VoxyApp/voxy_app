//! Права для голосовых каналов
//! Биты 80-95

use super::PermMask;

// Константы смещения для этой секции
const OFFSET: u8 = 80;
const MASK: u128 = 0xFFFF << 80; // биты 80-95

/// Базовые голосовые права (биты 80-83)
#[repr(u8)]
pub enum VoiceBit {
    /// Подключаться к голосовому каналу
    Connect = 80,
    /// Говорить
    Speak = 81,
    /// Использовать голосовую активность (voice activity)
    UseVoiceActivity = 82,
    /// Использовать push-to-talk
    UsePushToTalk = 83,
}

/// Права управления звуком (биты 84-87)
#[repr(u8)]
pub enum AudioBit {
    /// Заглушать себя
    SelfMute = 84,
    /// Отключать звук других
    MuteOthers = 85,
    /// Отключать микрофон других
    DeafOthers = 86,
    /// Регулировать громкость других
    AdjustVolume = 87,
}

/// Права управления каналом (биты 88-91)
#[repr(u8)]
pub enum ManageBit {
    /// Перемещать участников между каналами
    MoveMembers = 88,
    /// Отключать звук всем
    ServerMute = 89,
    /// Отключать микрофон всем
    ServerDeaf = 90,
    /// Устанавливать лимит участников
    SetUserLimit = 91,
}

/// Права приоритета (биты 92-95)
#[repr(u8)]
pub enum PriorityBit {
    /// Приоритетный режим (меньше шумодав)
    PrioritySpeaker = 92,
    /// Режим "сцена" (stage)
    StageModerator = 93,
    /// Запись голосового канала
    Record = 94,
    /// Трансляция видео/экрана
    Stream = 95,
}

/// View для работы с голосовыми правами (80-95)
pub struct VoiceView<'a>(&'a mut PermMask);

impl<'a> VoiceView<'a> {
    pub fn new(mask: &'a mut PermMask) -> Self {
        Self(mask)
    }
}

/// # Базовые права
impl<'a> VoiceView<'a> {
    /// Может подключаться к голосовому каналу
    pub fn can_connect(&self) -> bool {
        self.0.has_bit(VoiceBit::Connect as u8)
    }

    pub fn set_connect(&mut self) {
        self.0.set_bit(VoiceBit::Connect as u8);
    }

    /// Может говорить
    pub fn can_speak(&self) -> bool {
        self.0.has_bit(VoiceBit::Speak as u8)
    }

    pub fn set_speak(&mut self) {
        self.0.set_bit(VoiceBit::Speak as u8);
    }

    /// Может использовать voice activity
    pub fn can_use_voice_activity(&self) -> bool {
        self.0.has_bit(VoiceBit::UseVoiceActivity as u8)
    }

    pub fn set_use_voice_activity(&mut self) {
        self.0.set_bit(VoiceBit::UseVoiceActivity as u8);
    }

    /// Может использовать push-to-talk
    pub fn can_use_push_to_talk(&self) -> bool {
        self.0.has_bit(VoiceBit::UsePushToTalk as u8)
    }

    pub fn set_use_push_to_talk(&mut self) {
        self.0.set_bit(VoiceBit::UsePushToTalk as u8);
    }
}

/// # Управление звуком
impl<'a> VoiceView<'a> {
    /// Может заглушать себя
    pub fn can_self_mute(&self) -> bool {
        self.0.has_bit(AudioBit::SelfMute as u8)
    }

    pub fn set_self_mute(&mut self) {
        self.0.set_bit(AudioBit::SelfMute as u8);
    }

    /// Может отключать звук других
    pub fn can_mute_others(&self) -> bool {
        self.0.has_bit(AudioBit::MuteOthers as u8)
    }

    pub fn set_mute_others(&mut self) {
        self.0.set_bit(AudioBit::MuteOthers as u8);
    }

    /// Может отключать микрофон других
    pub fn can_deaf_others(&self) -> bool {
        self.0.has_bit(AudioBit::DeafOthers as u8)
    }

    pub fn set_deaf_others(&mut self) {
        self.0.set_bit(AudioBit::DeafOthers as u8);
    }

    /// Может регулировать громкость других
    pub fn can_adjust_volume(&self) -> bool {
        self.0.has_bit(AudioBit::AdjustVolume as u8)
    }

    pub fn set_adjust_volume(&mut self) {
        self.0.set_bit(AudioBit::AdjustVolume as u8);
    }
}

/// # Управление каналом
impl<'a> VoiceView<'a> {
    /// Может перемещать участников
    pub fn can_move_members(&self) -> bool {
        self.0.has_bit(ManageBit::MoveMembers as u8)
    }

    pub fn set_move_members(&mut self) {
        self.0.set_bit(ManageBit::MoveMembers as u8);
    }

    /// Может отключать звук всем
    pub fn can_server_mute(&self) -> bool {
        self.0.has_bit(ManageBit::ServerMute as u8)
    }

    pub fn set_server_mute(&mut self) {
        self.0.set_bit(ManageBit::ServerMute as u8);
    }

    /// Может отключать микрофон всем
    pub fn can_server_deaf(&self) -> bool {
        self.0.has_bit(ManageBit::ServerDeaf as u8)
    }

    pub fn set_server_deaf(&mut self) {
        self.0.set_bit(ManageBit::ServerDeaf as u8);
    }

    /// Может устанавливать лимит участников
    pub fn can_set_user_limit(&self) -> bool {
        self.0.has_bit(ManageBit::SetUserLimit as u8)
    }

    pub fn set_set_user_limit(&mut self) {
        self.0.set_bit(ManageBit::SetUserLimit as u8);
    }
}

/// # Приоритетные права
impl<'a> VoiceView<'a> {
    /// Приоритетный режим
    pub fn can_priority_speaker(&self) -> bool {
        self.0.has_bit(PriorityBit::PrioritySpeaker as u8)
    }

    pub fn set_priority_speaker(&mut self) {
        self.0.set_bit(PriorityBit::PrioritySpeaker as u8);
    }

    /// Модератор сцены (stage)
    pub fn can_stage_moderator(&self) -> bool {
        self.0.has_bit(PriorityBit::StageModerator as u8)
    }

    pub fn set_stage_moderator(&mut self) {
        self.0.set_bit(PriorityBit::StageModerator as u8);
    }

    /// Может записывать
    pub fn can_record(&self) -> bool {
        self.0.has_bit(PriorityBit::Record as u8)
    }

    pub fn set_record(&mut self) {
        self.0.set_bit(PriorityBit::Record as u8);
    }

    /// Может стримить видео/экран
    pub fn can_stream(&self) -> bool {
        self.0.has_bit(PriorityBit::Stream as u8)
    }

    pub fn set_stream(&mut self) {
        self.0.set_bit(PriorityBit::Stream as u8);
    }
}

impl<'a> From<&'a mut PermMask> for VoiceView<'a> {
    fn from(mask: &'a mut PermMask) -> Self {
        Self::new(mask)
    }
}

/// Предопределенные комбинации прав для голосовых каналов
pub mod roles {
    use super::*;

    /// Слушатель (только слушать)
    pub const LISTENER: u128 = (1 << VoiceBit::Connect as u128);

    /// Говорящий
    pub const SPEAKER: u128 =
        LISTENER | (1 << VoiceBit::Speak as u128) | (1 << AudioBit::SelfMute as u128);

    /// Участник с voice activity
    pub const VOICE_USER: u128 = SPEAKER | (1 << VoiceBit::UseVoiceActivity as u128);

    /// Участник с push-to-talk
    pub const PTT_USER: u128 = SPEAKER | (1 << VoiceBit::UsePushToTalk as u128);

    /// Модератор голосового канала
    pub const MODERATOR: u128 = VOICE_USER
        | (1 << AudioBit::MuteOthers as u128)
        | (1 << AudioBit::DeafOthers as u128)
        | (1 << ManageBit::MoveMembers as u128);

    /// Администратор голосового канала
    pub const ADMIN: u128 = MODERATOR
        | (1 << ManageBit::ServerMute as u128)
        | (1 << ManageBit::ServerDeaf as u128)
        | (1 << ManageBit::SetUserLimit as u128)
        | (1 << PriorityBit::PrioritySpeaker as u128);

    /// Ведущий сцены (stage)
    pub const STAGE_HOST: u128 =
        ADMIN | (1 << PriorityBit::StageModerator as u128) | (1 << PriorityBit::Stream as u128);

    /// Запись/стриминг
    pub const BROADCASTER: u128 =
        SPEAKER | (1 << PriorityBit::Record as u128) | (1 << PriorityBit::Stream as u128);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_voice_basic_bits() {
        let mut mask = PermMask::none();

        {
            let mut voice = VoiceView::new(&mut mask);
            voice.set_connect();
            voice.set_speak();
            voice.set_use_voice_activity();
            voice.set_use_push_to_talk();
        }

        let voice = VoiceView::new(&mut mask);
        assert!(voice.can_connect());
        assert!(voice.can_speak());
        assert!(voice.can_use_voice_activity());
        assert!(voice.can_use_push_to_talk());
    }

    #[test]
    fn test_audio_bits() {
        let mut mask = PermMask::none();

        {
            let mut voice = VoiceView::new(&mut mask);
            voice.set_self_mute();
            voice.set_mute_others();
            voice.set_deaf_others();
            voice.set_adjust_volume();
        }

        let voice = VoiceView::new(&mut mask);
        assert!(voice.can_self_mute());
        assert!(voice.can_mute_others());
        assert!(voice.can_deaf_others());
        assert!(voice.can_adjust_volume());
    }

    #[test]
    fn test_voice_manage_bits() {
        let mut mask = PermMask::none();

        {
            let mut voice = VoiceView::new(&mut mask);
            voice.set_move_members();
            voice.set_server_mute();
            voice.set_server_deaf();
            voice.set_set_user_limit();
        }

        let voice = VoiceView::new(&mut mask);
        assert!(voice.can_move_members());
        assert!(voice.can_server_mute());
        assert!(voice.can_server_deaf());
        assert!(voice.can_set_user_limit());
    }

    #[test]
    fn test_priority_bits() {
        let mut mask = PermMask::none();

        {
            let mut voice = VoiceView::new(&mut mask);
            voice.set_priority_speaker();
            voice.set_stage_moderator();
            voice.set_record();
            voice.set_stream();
        }

        let voice = VoiceView::new(&mut mask);
        assert!(voice.can_priority_speaker());
        assert!(voice.can_stage_moderator());
        assert!(voice.can_record());
        assert!(voice.can_stream());
    }

    #[test]
    fn test_voice_roles() {
        use roles::*;

        let listener = PermMask::from_bits(LISTENER);
        let speaker = PermMask::from_bits(SPEAKER);
        let voice_user = PermMask::from_bits(VOICE_USER);
        let moderator = PermMask::from_bits(MODERATOR);
        let admin = PermMask::from_bits(ADMIN);
        let stage_host = PermMask::from_bits(STAGE_HOST);
        let broadcaster = PermMask::from_bits(BROADCASTER);

        // LISTENER
        assert!(listener.has_bit(VoiceBit::Connect as u8));
        assert!(!listener.has_bit(VoiceBit::Speak as u8));

        // SPEAKER
        assert!(speaker.has_bit(VoiceBit::Speak as u8));
        assert!(speaker.has_bit(AudioBit::SelfMute as u8));
        assert!(!speaker.has_bit(VoiceBit::UseVoiceActivity as u8));

        // VOICE_USER
        assert!(voice_user.has_bit(VoiceBit::UseVoiceActivity as u8));
        assert!(!voice_user.has_bit(AudioBit::MuteOthers as u8));

        // MODERATOR
        assert!(moderator.has_bit(AudioBit::MuteOthers as u8));
        assert!(moderator.has_bit(ManageBit::MoveMembers as u8));
        assert!(!moderator.has_bit(ManageBit::ServerMute as u8));

        // ADMIN
        assert!(admin.has_bit(ManageBit::ServerMute as u8));
        assert!(admin.has_bit(PriorityBit::PrioritySpeaker as u8));
        assert!(!admin.has_bit(PriorityBit::StageModerator as u8));

        // STAGE_HOST
        assert!(stage_host.has_bit(PriorityBit::StageModerator as u8));
        assert!(stage_host.has_bit(PriorityBit::Stream as u8));

        // BROADCASTER
        assert!(broadcaster.has_bit(PriorityBit::Record as u8));
        assert!(broadcaster.has_bit(PriorityBit::Stream as u8));
        assert!(!broadcaster.has_bit(VoiceBit::UseVoiceActivity as u8));
    }

    #[test]
    fn test_voice_all_methods() {
        let mut mask = PermMask::none();
        let mut voice = VoiceView::new(&mut mask);

        // Проверяем все группы методов
        voice.set_connect();
        assert!(voice.can_connect());

        voice.set_self_mute();
        assert!(voice.can_self_mute());

        voice.set_move_members();
        assert!(voice.can_move_members());

        voice.set_priority_speaker();
        assert!(voice.can_priority_speaker());
    }

    #[test]
    fn test_voice_compatibility() {
        let mut mask = PermMask::none();
        let mut voice = VoiceView::new(&mut mask);

        // Проверяем, что права работают вместе
        voice.set_connect();
        voice.set_speak();
        voice.set_mute_others();
        voice.set_priority_speaker();

        assert!(voice.can_connect());
        assert!(voice.can_speak());
        assert!(voice.can_mute_others());
        assert!(voice.can_priority_speaker());
    }
}
