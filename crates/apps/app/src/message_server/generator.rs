//! Fake content generation owned by the message domain.
use super::domain::{ChatMessageItem, MessageAttachment, ReactionKind};
use lib_protocol::identifiers::MessageId;

/// Xorshift PRNG for deterministic-ish mock message generation.
/// Seeded from system time; no external dependency required.
pub struct SimpleRng {
    state: u64,
}

impl SimpleRng {
    pub fn new() -> Self {
        let seed = lib_utils::time::SystemTime::now()
            .duration_since(lib_utils::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0xDEAD_BEEF_CAFE_BABE);
        Self {
            state: seed.wrapping_mul(0x9E3779B97F4A7C15),
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    pub fn range(&mut self, min: usize, max: usize) -> usize {
        if min >= max {
            return min;
        }
        let span = max - min;
        min + ((self.next_u64() as usize) % span)
    }

    pub fn word(&mut self) -> String {
        let len = self.range(4, 21);
        let consonants = [
            "б", "в", "г", "д", "ж", "з", "к", "л", "м", "н", "п", "р", "с", "т", "ф", "х", "ц",
            "ч", "ш", "щ", "b", "c", "d", "f", "g", "h", "k", "l", "m", "n", "p", "r", "s", "t",
            "v", "w", "x", "z",
        ];
        let vowels = [
            "а", "е", "ё", "и", "о", "у", "ы", "э", "ю", "я", "a", "e", "i", "o", "u", "y",
        ];
        let mut s = String::with_capacity(len);
        for i in 0..len {
            if i % 2 == 0 {
                s.push_str(consonants[self.range(0, consonants.len())]);
            } else {
                s.push_str(vowels[self.range(0, vowels.len())]);
            }
        }
        s
    }

    pub fn random_text(&mut self) -> String {
        let word_count = self.range(3, 101);
        let mut words: Vec<String> = Vec::with_capacity(word_count);
        for _ in 0..word_count {
            words.push(self.word());
        }
        words.join(" ")
    }
}

impl Default for SimpleRng {
    fn default() -> Self {
        Self::new()
    }
}

/// Generate a random mock message for the fake history.
pub fn mock_message(rng: &mut SimpleRng, id: MessageId, is_channel: bool) -> ChatMessageItem {
    const CHAT_AUTHORS: [&str; 6] = [
        "Аня Соколова",
        "Избранное",
        "Кирилл Петров",
        "Дмитрий Волков",
        "Вадим Морозов",
        "Макс Ковалёв",
    ];
    const CHANNEL_AUTHORS: [&str; 5] = [
        "Кирилл Петров",
        "Аня Соколова",
        "Дмитрий Волков",
        "Вадим Морозов",
        "Избранное",
    ];
    let (authors, own_idx): (&[&str], usize) = if is_channel {
        (&CHANNEL_AUTHORS, 4)
    } else {
        (&CHAT_AUTHORS, 1)
    };
    let author_idx = rng.range(0, authors.len());
    let hour = 9 + rng.range(0, 14);
    let minute = rng.range(0, 60);
    let text = rng.random_text();
    let (attachment, reactions) = if is_channel {
        (None, Vec::new())
    } else {
        let attachment = if rng.range(0, 10) < 2 {
            Some(MessageAttachment::File {
                name: format!("file_{}.bin", rng.range(0, 500)),
                size_label: format!("{} KB", rng.range(1, 500)),
            })
        } else if rng.range(0, 15) < 1 {
            Some(MessageAttachment::VoiceNote {
                duration_secs: rng.range(5, 61) as u32,
                samples: vec![0.2, 0.5, 0.7],
            })
        } else {
            None
        };
        let reactions = if rng.range(0, 5) == 0 {
            vec![(ReactionKind::Like, rng.range(1, 6) as u32, true)]
        } else {
            Vec::new()
        };
        (attachment, reactions)
    };
    ChatMessageItem {
        id,
        author: authors[author_idx].into(),
        is_own: author_idx == own_idx,
        text,
        timestamp: format!("{hour:02}:{minute:02}"),
        attachment,
        reactions,
        rev: 0,
    }
}
