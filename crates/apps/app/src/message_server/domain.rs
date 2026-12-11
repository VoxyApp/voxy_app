//! Portable message payload domain, independent of UI and SQLx.
use lib_protocol::identifiers::MessageId;
use serde::{Deserialize, Serialize};

/// Объявляет реакции одним списком: вариант, эмодзи и имя. Порядок — порядок в панели выбора
/// (по семь в ряд). Новые реакции добавляются только в конец: вариант сериализуется по номеру,
/// и сохранённые сообщения должны читаться как раньше.
macro_rules! reactions {
    ($($variant:ident => ($emoji:literal, $name:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
        pub enum ReactionKind {
            $($variant),+
        }

        impl ReactionKind {
            /// Все реакции в порядке панели выбора.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// Эмодзи без селектора вариации (U+FE0F): моноширинный шрифт egui его не знает.
            pub const fn emoji(self) -> &'static str {
                match self {
                    $(Self::$variant => $emoji),+
                }
            }

            /// Короткое имя для подсказок и поиска.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name),+
                }
            }
        }
    };
}

reactions! {
    Like => ("👍", "нравится"),
    Heart => ("❤", "сердце"),
    Fire => ("🔥", "огонь"),
    Laugh => ("😂", "смешно"),
    Rocket => ("🚀", "ракета"),
    Clap => ("👏", "аплодисменты"),
    Party => ("🎉", "праздник"),
    Grin => ("😀", "улыбка"),
    HeartEyes => ("😍", "восторг"),
    Cool => ("😎", "круто"),
    Think => ("🤔", "задумался"),
    Sad => ("😢", "грустно"),
    Sob => ("😭", "плачу"),
    Angry => ("😡", "злость"),
    Shock => ("😱", "шок"),
    Pray => ("🙏", "спасибо"),
    Muscle => ("💪", "сила"),
    Eyes => ("👀", "смотрю"),
    Hundred => ("💯", "сто"),
    Check => ("✅", "готово"),
    Cross => ("❌", "нет"),
    ThumbDown => ("👎", "не нравится"),
    Wink => ("😉", "подмигиваю"),
    Smile => ("😊", "приятно"),
    Surprised => ("😮", "удивление"),
    Handshake => ("🤝", "договорились"),
    Ok => ("👌", "отлично"),
    Sparkles => ("✨", "блеск"),
    BrokenHeart => ("💔", "разбитое сердце"),
    BlueHeart => ("💙", "синее сердце"),
    GreenHeart => ("💚", "зелёное сердце"),
    Rainbow => ("🌈", "радуга"),
    Star => ("⭐", "звезда"),
    Trophy => ("🏆", "кубок"),
    Bulb => ("💡", "идея"),
    Cake => ("🎂", "торт"),
    Gift => ("🎁", "подарок"),
    Crown => ("👑", "корона"),
    Skull => ("💀", "умираю"),
    Robot => ("🤖", "робот"),
    Raised => ("🙌", "ура"),
    Sleepy => ("😴", "сплю"),
}

impl ReactionKind {
    /// Самые частые реакции (демо-данные и быстрый доступ).
    pub const COMMON: [Self; 5] = [
        Self::Like,
        Self::Heart,
        Self::Fire,
        Self::Laugh,
        Self::Rocket,
    ];
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum MessageAttachment {
    VoiceNote {
        duration_secs: u32,
        samples: Vec<f32>,
    },
    File {
        name: String,
        size_label: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatMessageItem {
    pub id: MessageId,
    pub author: String,
    pub is_own: bool,
    pub text: String,
    pub timestamp: String,
    pub attachment: Option<MessageAttachment>,
    pub reactions: Vec<(ReactionKind, u32, bool)>,
    /// Локальная ревизия содержимого: уникальна для каждой версии сообщения в этом процессе
    /// (выдаёт `MessageViewStore`), не хранится и не передаётся. Ключ кэшей раскладки текста.
    #[serde(skip)]
    pub rev: u32,
}

#[cfg(test)]
mod reaction_tests {
    use super::ReactionKind;
    use rustc_hash::FxHashSet;

    #[test]
    fn palette_is_a_full_grid_of_unique_emoji() {
        assert_eq!(
            ReactionKind::ALL.len() % 7,
            0,
            "панель — целое число рядов по 7"
        );
        assert!(
            ReactionKind::ALL.len() >= 7 * 5,
            "больше четырёх рядов: есть что прокручивать"
        );
        let emoji: FxHashSet<_> = ReactionKind::ALL.iter().map(|k| k.emoji()).collect();
        assert_eq!(
            emoji.len(),
            ReactionKind::ALL.len(),
            "эмодзи не повторяются"
        );
        let names: FxHashSet<_> = ReactionKind::ALL.iter().map(|k| k.name()).collect();
        assert_eq!(names.len(), ReactionKind::ALL.len(), "имена не повторяются");
    }

    #[test]
    fn emoji_have_no_variation_selector_and_are_single_symbols() {
        for kind in ReactionKind::ALL {
            let e = kind.emoji();
            assert!(!e.contains('\u{FE0F}'), "{kind:?}: селектор вариации");
            assert_eq!(e.chars().count(), 1, "{kind:?}: одна кодовая точка");
        }
    }

    /// Сохранённые сообщения хранят реакцию по номеру варианта: первые пять не двигаются.
    #[test]
    fn the_original_five_keep_their_serialized_positions() {
        let first: Vec<_> = ReactionKind::ALL.iter().take(5).copied().collect();
        assert_eq!(first, ReactionKind::COMMON);
        let json = serde_json::to_string(&ReactionKind::Rocket).unwrap();
        assert_eq!(json, "\"Rocket\"");
        let back: ReactionKind = serde_json::from_str("\"Like\"").unwrap();
        assert_eq!(back, ReactionKind::Like);
    }
}
