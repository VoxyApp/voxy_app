//! Wire-kind: `< 0x0100` — команда, `0x0100..=0x01FF` — событие.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Сырой u16 kind в `Envelope`.
///
/// `#[repr(transparent)]` — layout совпадает с `u16`. Wire-размер зависит от
/// MessagePack-тега: fixint (1 байт) для команд 0..=127, uint8 (2 байта) для
/// команд 128..=255 и событий 0..=127, uint16 (3 байта) для событий 128..=255.
///
/// Раскладка:
/// - `0x0000..=0x00FF` — команда (код в младшем байте)
/// - `0x0100..=0x01FF` — событие (код в младшем байте)
/// - `>= 0x0200`       — невалидно (отвергается в header-парсере)
///
/// Тип distinct от `u16`, чтобы нельзя было случайно передать произвольное
/// число вместо kind.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EnvelopeKind(pub u16);

impl EnvelopeKind {
    /// База для команд.
    pub const COMMAND_BASE: u16 = 0x0000;
    /// База для событий.
    pub const EVENT_BASE: u16 = 0x0100;
    /// Маска младшего байта (код варианта).
    pub const VALUE_MASK: u16 = 0x00FF;
    /// Максимально допустимое значение kind.
    pub const VALID_MAX: u16 = 0x01FF;

    #[inline]
    pub const fn raw(self) -> u16 {
        self.0
    }

    #[inline]
    pub const fn is_command(self) -> bool {
        self.0 < Self::EVENT_BASE
    }

    #[inline]
    pub const fn is_event(self) -> bool {
        self.0 >= Self::EVENT_BASE && self.0 <= Self::VALID_MAX
    }

    /// Код команды. `None`, если это не команда или значение вне диапазона.
    #[inline]
    pub const fn command_byte(self) -> Option<u8> {
        if self.is_command() {
            Some((self.0 & Self::VALUE_MASK) as u8)
        } else {
            None
        }
    }

    /// Код события. `None`, если это не событие или значение вне диапазона.
    #[inline]
    pub const fn event_byte(self) -> Option<u8> {
        if self.is_event() {
            Some((self.0 & Self::VALUE_MASK) as u8)
        } else {
            None
        }
    }

    /// Байт команды → `EnvelopeKind`.
    #[inline]
    pub const fn from_command(byte: u8) -> Self {
        Self(Self::COMMAND_BASE | byte as u16)
    }

    /// Байт события → `EnvelopeKind`.
    #[inline]
    pub const fn from_event(byte: u8) -> Self {
        Self(Self::EVENT_BASE | byte as u16)
    }
}

impl Serialize for EnvelopeKind {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u16(self.0)
    }
}

impl<'de> Deserialize<'de> for EnvelopeKind {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        u16::deserialize(d).map(Self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repr_is_transparent() {
        assert_eq!(std::mem::size_of::<EnvelopeKind>(), 2);
        assert_eq!(std::mem::align_of::<EnvelopeKind>(), 2);
    }

    #[test]
    fn command_event_detection() {
        assert!(EnvelopeKind(0x0000).is_command());
        assert!(EnvelopeKind(0x007F).is_command());
        assert!(EnvelopeKind(0x00FF).is_command());
        assert!(EnvelopeKind(0x0100).is_event());
        assert!(EnvelopeKind(0x01FF).is_event());
        // вне диапазона — ни команда, ни событие
        assert!(!EnvelopeKind(0x0200).is_command());
        assert!(!EnvelopeKind(0x0200).is_event());
        assert!(!EnvelopeKind(0xFFFF).is_command());
        assert!(!EnvelopeKind(0xFFFF).is_event());
    }

    #[test]
    fn codes() {
        assert_eq!(EnvelopeKind(0x0004).command_byte(), Some(4));
        assert_eq!(EnvelopeKind(0x0004).event_byte(), None);
        assert_eq!(EnvelopeKind(0x0103).event_byte(), Some(3));
        assert_eq!(EnvelopeKind(0x0103).command_byte(), None);
        assert_eq!(EnvelopeKind(0x0200).command_byte(), None);
        assert_eq!(EnvelopeKind(0x0200).event_byte(), None);
    }

    #[test]
    fn constructors_accept_all_u8() {
        for b in 0..=255u8 {
            let k = EnvelopeKind::from_command(b);
            assert!(k.is_command());
            assert_eq!(k.command_byte(), Some(b));

            let k = EnvelopeKind::from_event(b);
            assert!(k.is_event());
            assert_eq!(k.event_byte(), Some(b));
        }
    }

    #[test]
    fn command_and_event_never_overlap() {
        for b in 0..=255u8 {
            let cmd = EnvelopeKind::from_command(b);
            let evt = EnvelopeKind::from_event(b);
            assert_ne!(cmd, evt);
            assert_ne!(
                cmd.raw() & EnvelopeKind::EVENT_BASE,
                EnvelopeKind::EVENT_BASE
            );
            assert_eq!(
                evt.raw() & EnvelopeKind::EVENT_BASE,
                EnvelopeKind::EVENT_BASE
            );
        }
    }

    #[test]
    fn serde_is_u16() {
        // команды 0..127 — fixint (1 байт)
        let k = EnvelopeKind::from_command(42);
        let bytes = rmp_serde::to_vec(&k).unwrap();
        assert_eq!(bytes, vec![0x2a]);
        let back: EnvelopeKind = rmp_serde::from_slice(&bytes).unwrap();
        assert_eq!(back, k);

        // команды 128..255 — uint8 (2 байта)
        let k = EnvelopeKind::from_command(200);
        let bytes = rmp_serde::to_vec(&k).unwrap();
        assert_eq!(bytes, vec![0xcc, 0xc8]);
        let back: EnvelopeKind = rmp_serde::from_slice(&bytes).unwrap();
        assert_eq!(back, k);

        // события — uint16 (3 байта)
        let k = EnvelopeKind::from_event(3);
        let bytes = rmp_serde::to_vec(&k).unwrap();
        assert_eq!(bytes, vec![0xcd, 0x01, 0x03]);
        let back: EnvelopeKind = rmp_serde::from_slice(&bytes).unwrap();
        assert_eq!(back, k);
    }
}
