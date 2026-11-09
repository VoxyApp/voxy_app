use crate::{Ssrc, define_enum_with_values};

define_enum_with_values! {
    #[derive(Hash, PartialOrd, Ord)]
    /// Тип медиа-источника в SFU.
    ///
    /// ⚠️ Wire format. Только аппендить.
    pub enum SourceKind {
        unknown_error: UnknownSourceKind
        repr: u32;

        System       = 0 => "system",
        Mic          = 1 => "mic",
        MixedAudio   = 2 => "mix",
        Screen       = 3 => "screen",
        Webcam       = 4 => "cam",
        Demo         = 5 => "demo",
        ProcessAudio = 6 => "proc",
    }
}

impl SourceKind {
    pub const STRIDE: u32 = 10_000;

    const BASES: [Self; 7] = [
        Self::System,
        Self::Mic,
        Self::MixedAudio,
        Self::Screen,
        Self::Webcam,
        Self::Demo,
        Self::ProcessAudio,
    ];

    #[inline(always)]
    pub const fn base(self) -> u32 {
        self as u32 * Self::STRIDE
    }

    #[inline(always)]
    pub const fn range(self) -> std::ops::Range<u32> {
        self.base()..(self.base() + Self::STRIDE)
    }

    #[inline(always)]
    pub const fn from_ssrc(ssrc: Ssrc) -> Option<Self> {
        let idx = ssrc.0 / Self::STRIDE;
        if idx < Self::BASES.len() as u32 {
            Some(Self::BASES[idx as usize])
        } else {
            None
        }
    }
}

impl std::fmt::Display for SourceKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bases_match_discriminants() {
        for (i, kind) in SourceKind::BASES.into_iter().enumerate() {
            assert_eq!(
                kind as u32, i as u32,
                "BASES[{i}] = {kind:?} but discriminant is {}",
                kind as u32,
            );
        }
    }

    #[test]
    fn base_is_discriminant_times_stride() {
        for kind in SourceKind::BASES {
            assert_eq!(kind.base(), kind as u32 * SourceKind::STRIDE);
        }
    }

    #[test]
    fn range_covers_exactly_stride_values() {
        for kind in SourceKind::BASES {
            let r = kind.range();
            assert_eq!(r.end - r.start, SourceKind::STRIDE, "{kind:?}");
            assert!(!r.is_empty());
        }
    }

    #[test]
    fn ranges_do_not_overlap() {
        let mut prev_end = 0u32;
        for kind in SourceKind::BASES {
            let r = kind.range();
            assert!(r.start >= prev_end, "{kind:?} range overlaps previous");
            prev_end = r.end;
        }
    }

    #[test]
    fn from_ssrc_roundtrip() {
        for kind in SourceKind::BASES {
            // первый ssrc в диапазоне
            assert_eq!(
                SourceKind::from_ssrc(Ssrc(kind.base())),
                Some(kind),
                "{kind:?}"
            );
            // последний ssrc в диапазоне
            assert_eq!(
                SourceKind::from_ssrc(Ssrc(kind.base() + SourceKind::STRIDE - 1)),
                Some(kind),
                "{kind:?} upper bound",
            );
        }
    }

    #[test]
    fn from_ssrc_rejects_out_of_range() {
        let max_end = SourceKind::BASES.last().copied().unwrap().range().end;
        assert_eq!(SourceKind::from_ssrc(Ssrc(max_end)), None);
        assert_eq!(SourceKind::from_ssrc(Ssrc(u32::MAX)), None);
    }

    #[test]
    fn from_ssrc_boundaries() {
        // System = 0..10_000
        assert_eq!(SourceKind::from_ssrc(Ssrc(0)), Some(SourceKind::System));
        assert_eq!(SourceKind::from_ssrc(Ssrc(9_999)), Some(SourceKind::System));
        // Mic = 10_000..20_000
        assert_eq!(SourceKind::from_ssrc(Ssrc(10_000)), Some(SourceKind::Mic));
        assert_eq!(SourceKind::from_ssrc(Ssrc(19_999)), Some(SourceKind::Mic));
        // Screen = 30_000..40_000
        assert_eq!(
            SourceKind::from_ssrc(Ssrc(30_000)),
            Some(SourceKind::Screen)
        );
        // ProcessAudio = 60_000..70_000
        assert_eq!(
            SourceKind::from_ssrc(Ssrc(69_999)),
            Some(SourceKind::ProcessAudio),
        );
        assert_eq!(SourceKind::from_ssrc(Ssrc(70_000)), None);
    }

    #[test]
    fn display_is_stable() {
        // Display используется в логах — не должен молча меняться
        assert_eq!(SourceKind::System.to_string(), "system");
        assert_eq!(SourceKind::Mic.to_string(), "mic");
        assert_eq!(SourceKind::MixedAudio.to_string(), "mix");
        assert_eq!(SourceKind::Screen.to_string(), "screen");
        assert_eq!(SourceKind::Webcam.to_string(), "cam");
        assert_eq!(SourceKind::Demo.to_string(), "demo");
        assert_eq!(SourceKind::ProcessAudio.to_string(), "proc");
    }

    #[test]
    #[cfg(feature = "codec")]
    fn serde_repr_is_stable() {
        // Wire format зафиксирован #[repr(u32)] + serde_repr.
        // Если этот тест падает — сломана совместимость со старыми клиентами.
        let expected: &[(SourceKind, u32)] = &[
            (SourceKind::System, 0),
            (SourceKind::Mic, 1),
            (SourceKind::MixedAudio, 2),
            (SourceKind::Screen, 3),
            (SourceKind::Webcam, 4),
            (SourceKind::Demo, 5),
            (SourceKind::ProcessAudio, 6),
        ];

        for (kind, wire) in expected {
            let bytes = rmp_serde::to_vec(kind).unwrap();
            let decoded: SourceKind = rmp_serde::from_slice(&bytes).unwrap();
            assert_eq!(decoded, *kind, "roundtrip failed for {kind:?}");
            assert_eq!(*kind as u32, *wire, "wire value changed for {kind:?}");
        }
    }
}
