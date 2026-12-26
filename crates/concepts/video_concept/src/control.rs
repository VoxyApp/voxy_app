use lib_protocol::Identity;

use crate::consts::{
    ADAPTIVE_BACK_DIRTY_PERMILLE, ADAPTIVE_BACK_HOLD_MS, ADAPTIVE_FAST_DIRTY_PERMILLE,
    ADAPTIVE_FAST_HOLD_MS, ADAPTIVE_NORM_DIRTY_PERMILLE, ADAPTIVE_NORM_HOLD_MS,
    DATAGRAM_HEADER_BYTES, DEFAULT_MAX_DATAGRAM_SIZE, ENTROPY_HW_PERMILLE_DESKTOP,
    ENTROPY_HW_PERMILLE_MOBILE_BALANCED, ENTROPY_HW_PERMILLE_MOBILE_ECO, ENTROPY_MIN_DIRTY_DESKTOP,
    ENTROPY_MIN_DIRTY_MOBILE, MAX_TILE_PAYLOAD, MAX_VOXY_WIRE_BYTES_DESKTOP,
    MAX_VOXY_WIRE_BYTES_MOBILE_BALANCED, MAX_VOXY_WIRE_BYTES_MOBILE_ECO, MOBILE_BALANCED_WORKERS,
    MOBILE_ECO_WORKERS, PARALLEL_MIN_DIRTY_DESKTOP, PARALLEL_MIN_DIRTY_MOBILE_BALANCED,
    PERMILLE_MAX, RIR_DIVISOR_HIGH, TILE_MTU_OVERHEAD_BYTES, VIDEO_RECEIVER_REPORT_BYTES,
};
use crate::format::{TileMode, VideoCodecId};
use crate::types::{
    BitrateKbps, FramesPerSec, MaxDatagramSize, MediaEpoch, Millis, Permille, Pixels, TileCount,
    WorkerCount,
};

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum QualityTier {
    Ultra = 0,  // 2K/4K
    High = 1,   // 1080p @ 60 FPS
    Medium = 2, // 1080p @ 30 FPS
    Low = 3,    // 720p @ 30 FPS / forced 4:2:0
    Potato = 4, // 480p @ 15 FPS / медленный RIR
}

/// Профиль энергопотребления (управляет потоками, упаковкой Packed420 и порогом ухода на HW-кодек).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PowerProfile {
    /// Десктоп от сети: максимум чёткости (Raw420 вместо Packed420), многопоточность по порогу.
    Desktop = 0,
    /// Мобильный баланс: до 2 потоков, Packed420 (448 Б) для экономии радио, ранний уход в HW на фото.
    MobileBalanced = 1,
    /// Мобильный энергосберегающий: 1 поток (LITTLE-ядро), агрессивный уход в HW на фото.
    MobileEco = 2,
}

impl PowerProfile {
    /// Использовать ли битовую упаковку Packed420 (448 Б, 2 тайла на пакет) вместо Raw420 (768 Б).
    pub const fn prefer_packed_over_raw(self) -> bool {
        match self {
            Self::Desktop => false,
            Self::MobileBalanced | Self::MobileEco => true,
        }
    }

    /// Потолок wire-размера одного VoxyTile-кадра, после которого кадр прерывается в пользу H264Hw.
    pub const fn max_voxy_frame_wire_bytes(self) -> u32 {
        match self {
            Self::Desktop => MAX_VOXY_WIRE_BYTES_DESKTOP,
            Self::MobileBalanced => MAX_VOXY_WIRE_BYTES_MOBILE_BALANCED,
            Self::MobileEco => MAX_VOXY_WIRE_BYTES_MOBILE_ECO,
        }
    }

    /// Лимит потоков кодирования (None = авто по available_parallelism).
    pub const fn max_workers(self) -> Option<WorkerCount> {
        match self {
            Self::Desktop => None,
            Self::MobileBalanced => Some(WorkerCount(MOBILE_BALANCED_WORKERS)),
            Self::MobileEco => Some(WorkerCount(MOBILE_ECO_WORKERS)),
        }
    }

    /// Порог грязных тайлов для включения многопоточности (None = всегда 1 поток).
    pub const fn parallel_min_dirty_tiles(self) -> Option<TileCount> {
        match self {
            Self::Desktop => Some(TileCount(PARALLEL_MIN_DIRTY_DESKTOP)),
            Self::MobileBalanced => Some(TileCount(PARALLEL_MIN_DIRTY_MOBILE_BALANCED)),
            Self::MobileEco => None,
        }
    }

    /// Минимум грязных тайлов, при котором учитывается энтропийный триггер ухода в HW-кодек.
    pub const fn entropy_min_dirty_tiles(self) -> TileCount {
        match self {
            Self::Desktop => TileCount(ENTROPY_MIN_DIRTY_DESKTOP),
            Self::MobileBalanced | Self::MobileEco => TileCount(ENTROPY_MIN_DIRTY_MOBILE),
        }
    }

    /// Доля несжимаемых (Raw420/Packed420) тайлов в промилле, переводящая поток на H264Hw/HEVC.
    pub const fn entropy_hw_switch_permille(self) -> Permille {
        match self {
            Self::Desktop => Permille::new_clamped(ENTROPY_HW_PERMILLE_DESKTOP),
            Self::MobileBalanced => Permille::new_clamped(ENTROPY_HW_PERMILLE_MOBILE_BALANCED),
            Self::MobileEco => Permille::new_clamped(ENTROPY_HW_PERMILLE_MOBILE_ECO),
        }
    }

    /// Останавливать ли RIR после 1 полного обхода статичного экрана (Idle Silence).
    pub const fn rir_idle_silence(self) -> bool {
        true
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EarlyAbortReason {
    /// Доля несжимаемых (Raw420/Packed420) тайлов уже гарантированно превысила порог профиля.
    HighEntropy = 0,
    /// Накопленный wire-размер кадра превысил бюджет профиля.
    WireBudgetExceeded = 1,
}

/// Статистика кодирования одного кадра VoxyTile (вход для AdaptiveController и телеметрии).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FrameEncodeStats {
    pub dirty_tiles: TileCount,
    pub sub444_tiles: TileCount,
    pub sub420_tiles: TileCount,
    pub packed420_tiles: TileCount,
    pub raw420_tiles: TileCount,
    pub datagram_count: u16,
    pub wire_bytes: u32,
}

impl FrameEncodeStats {
    pub const fn new() -> Self {
        Self {
            dirty_tiles: TileCount(0),
            sub444_tiles: TileCount(0),
            sub420_tiles: TileCount(0),
            packed420_tiles: TileCount(0),
            raw420_tiles: TileCount(0),
            datagram_count: 0,
            wire_bytes: 0,
        }
    }

    #[inline(always)]
    pub fn record_tile(&mut self, mode: TileMode) {
        self.dirty_tiles.0 = self.dirty_tiles.0.saturating_add(1);
        match mode {
            TileMode::Sub444 => self.sub444_tiles.0 = self.sub444_tiles.0.saturating_add(1),
            TileMode::Sub420 => self.sub420_tiles.0 = self.sub420_tiles.0.saturating_add(1),
            TileMode::Packed420 => {
                self.packed420_tiles.0 = self.packed420_tiles.0.saturating_add(1)
            }
            TileMode::Raw420 => self.raw420_tiles.0 = self.raw420_tiles.0.saturating_add(1),
        }
    }

    #[inline(always)]
    pub const fn dirty_permille(self, total_tiles: TileCount) -> Permille {
        let total = total_tiles.as_u16() as u32;
        if total == 0 {
            return Permille::new_clamped(0);
        }
        let val = (self.dirty_tiles.as_u16() as u32 * PERMILLE_MAX as u32) / total;
        Permille::new_clamped(val as u16)
    }

    /// Доля несжимаемых (фото/видео) тайлов среди грязных тайлов кадра.
    #[inline(always)]
    pub const fn incompressible_permille(self) -> Permille {
        let dirty = self.dirty_tiles.as_u16() as u32;
        if dirty == 0 {
            return Permille::new_clamped(0);
        }
        let incomp = self.packed420_tiles.as_u16() as u32 + self.raw420_tiles.as_u16() as u32;
        let val = (incomp * PERMILLE_MAX as u32) / dirty;
        Permille::new_clamped(val as u16)
    }
}

/// Отчёт приёмника: Identity(6) + loss(2) + jitter(2) + rtt_echo(2) + reserved(2) = 14 Б.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoReceiverReport {
    pub identity: Identity,
    pub loss: Permille,
    pub jitter: Millis,
    pub rtt_echo: Millis,
}

impl VideoReceiverReport {
    pub const SIZE: usize = VIDEO_RECEIVER_REPORT_BYTES;

    pub const fn to_le_bytes(self) -> [u8; Self::SIZE] {
        let id = self.identity.to_le_bytes();
        let loss = self.loss.as_u16().to_le_bytes();
        let jitter = (self.jitter.0 as u16).to_le_bytes();
        let rtt = (self.rtt_echo.0 as u16).to_le_bytes();
        [
            id[0], id[1], id[2], id[3], id[4], id[5], loss[0], loss[1], jitter[0], jitter[1],
            rtt[0], rtt[1], 0, 0,
        ]
    }

    pub const fn try_from_slice(slice: &[u8]) -> Option<Self> {
        if slice.len() < Self::SIZE {
            return None;
        }
        let identity =
            Identity::from_le_bytes([slice[0], slice[1], slice[2], slice[3], slice[4], slice[5]]);
        let loss_raw = u16::from_le_bytes([slice[6], slice[7]]);
        let Some(loss) = Permille::try_new(loss_raw) else {
            return None;
        };
        let jitter = Millis(u16::from_le_bytes([slice[8], slice[9]]) as u32);
        let rtt_echo = Millis(u16::from_le_bytes([slice[10], slice[11]]) as u32);
        Some(Self {
            identity,
            loss,
            jitter,
            rtt_echo,
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BitrateController {
    pub target: BitrateKbps,
    pub min: BitrateKbps,
    pub max: BitrateKbps,
    pub tier: QualityTier,
    pub min_rtt: Option<Millis>,
    pub stable_duration: Millis,
    pub cooldown_remaining: Millis,
}

#[derive(Debug, Clone, Copy)]
pub struct AdaptiveController {
    pub active_codec: VideoCodecId,
    pub epoch: MediaEpoch,
    pub fast_dirty_duration: Millis,
    pub norm_dirty_duration: Millis,
    pub low_dirty_duration: Millis,
    pub back_hold_ms: u32,
}

impl AdaptiveController {
    pub const fn new(initial_codec: VideoCodecId, epoch: MediaEpoch) -> Self {
        Self {
            active_codec: initial_codec,
            epoch,
            fast_dirty_duration: Millis(0),
            norm_dirty_duration: Millis(0),
            low_dirty_duration: Millis(0),
            back_hold_ms: ADAPTIVE_BACK_HOLD_MS as u32,
        }
    }

    /// Проверяет прямо в цикле кодирования тайлов, нужно ли немедленно прервать VoxyTile-кадр
    /// до отправки в сеть и отдать этот же кадр в H264Hw.
    ///
    /// Для энтропии используется знаменатель `planned_dirty` (полное число грязных тайлов кадра),
    /// поэтому ложных срабатываний на небольшой фото-вставке в начале UI-кадра не бывает.
    pub fn check_early_abort(
        &self,
        planned_dirty: TileCount,
        stats: FrameEncodeStats,
        profile: PowerProfile,
        hw_available: bool,
    ) -> Option<EarlyAbortReason> {
        if !hw_available || self.active_codec != VideoCodecId::VoxyTile {
            return None;
        }

        if stats.wire_bytes >= profile.max_voxy_frame_wire_bytes() {
            return Some(EarlyAbortReason::WireBudgetExceeded);
        }

        let planned = planned_dirty.as_u16();
        if planned >= profile.entropy_min_dirty_tiles().as_u16() {
            let incomp = stats.packed420_tiles.as_u16() as u32 + stats.raw420_tiles.as_u16() as u32;
            let min_final_permille = (incomp * PERMILLE_MAX as u32) / planned as u32;
            if min_final_permille >= profile.entropy_hw_switch_permille().as_u16() as u32 {
                return Some(EarlyAbortReason::HighEntropy);
            }
        }

        None
    }

    /// Фиксирует ранний прерыв кадра VoxyTile -> H264Hw с инкрементом `MediaEpoch`.
    pub fn abort_to_hw(&mut self) -> VideoCodecId {
        self.switch_to(VideoCodecId::H264Hw)
    }

    /// Оценивает переход между VoxyTile и H264Hw по dirty%, энтропии и бюджету кадра.
    /// Возвращает `Some(new_codec)` при переключении (с инкрементом `MediaEpoch`).
    pub fn evaluate(
        &mut self,
        total_tiles: TileCount,
        stats: FrameEncodeStats,
        dt: Millis,
        profile: PowerProfile,
        hw_available: bool,
    ) -> Option<VideoCodecId> {
        if !hw_available {
            return None;
        }

        let dirty_p = stats.dirty_permille(total_tiles).as_u16();
        let high_entropy = stats.dirty_tiles >= profile.entropy_min_dirty_tiles()
            && stats.incompressible_permille() >= profile.entropy_hw_switch_permille();
        let wire_exceeded = stats.wire_bytes >= profile.max_voxy_frame_wire_bytes();

        match self.active_codec {
            VideoCodecId::VoxyTile => {
                if high_entropy || wire_exceeded {
                    return Some(self.switch_to(VideoCodecId::H264Hw));
                }

                if dirty_p >= ADAPTIVE_FAST_DIRTY_PERMILLE {
                    self.fast_dirty_duration.0 = self.fast_dirty_duration.0.saturating_add(dt.0);
                    self.norm_dirty_duration.0 = self.norm_dirty_duration.0.saturating_add(dt.0);
                } else if dirty_p >= ADAPTIVE_NORM_DIRTY_PERMILLE {
                    self.fast_dirty_duration.0 = 0;
                    self.norm_dirty_duration.0 = self.norm_dirty_duration.0.saturating_add(dt.0);
                } else {
                    self.fast_dirty_duration.0 = 0;
                    self.norm_dirty_duration.0 = 0;
                }

                if self.fast_dirty_duration.0 >= ADAPTIVE_FAST_HOLD_MS
                    || self.norm_dirty_duration.0 >= ADAPTIVE_NORM_HOLD_MS
                {
                    return Some(self.switch_to(VideoCodecId::H264Hw));
                }
                None
            }
            VideoCodecId::H264Hw => {
                if dirty_p <= ADAPTIVE_BACK_DIRTY_PERMILLE && !high_entropy && !wire_exceeded {
                    self.low_dirty_duration.0 = self.low_dirty_duration.0.saturating_add(dt.0);
                    if self.low_dirty_duration.0 >= self.back_hold_ms {
                        return Some(self.switch_to(VideoCodecId::VoxyTile));
                    }
                } else {
                    self.low_dirty_duration.0 = 0;
                }
                None
            }
            VideoCodecId::Passthrough => None,
        }
    }

    fn switch_to(&mut self, next: VideoCodecId) -> VideoCodecId {
        if self.active_codec == VideoCodecId::VoxyTile && next == VideoCodecId::H264Hw {
            self.back_hold_ms = (self.back_hold_ms.saturating_mul(2)).min(6_000);
        }
        self.active_codec = next;
        self.epoch = self.epoch.next();
        self.fast_dirty_duration.0 = 0;
        self.norm_dirty_duration.0 = 0;
        self.low_dirty_duration.0 = 0;
        next
    }
}

#[derive(Debug, Clone, Copy)]
pub struct VideoEncoderConfig {
    pub width: Pixels,
    pub height: Pixels,
    pub target_fps: FramesPerSec,
    pub min_bitrate: BitrateKbps,
    pub max_bitrate: BitrateKbps,
    pub max_datagram_size: Option<MaxDatagramSize>,
    pub rir_divisor: u16,
    pub power_profile: PowerProfile,
}

impl VideoEncoderConfig {
    pub const fn default_1080p60(power_profile: PowerProfile) -> Self {
        Self {
            width: Pixels(1920),
            height: Pixels(1080),
            target_fps: FramesPerSec(60),
            min_bitrate: BitrateKbps(500),
            max_bitrate: BitrateKbps(6000),
            max_datagram_size: Some(MaxDatagramSize(DEFAULT_MAX_DATAGRAM_SIZE)),
            rir_divisor: RIR_DIVISOR_HIGH,
            power_profile,
        }
    }

    /// Полезный размер тела одной датаграммы (без 16-байтного DatagramHeader).
    pub const fn max_datagram_payload(&self) -> usize {
        let mtu = match self.max_datagram_size {
            Some(m) => m.0 as usize,
            None => DEFAULT_MAX_DATAGRAM_SIZE as usize,
        };
        mtu.saturating_sub(DATAGRAM_HEADER_BYTES)
    }

    /// Максимальный payload одного тайла внутри батча: min(mtu - 22, 1100).
    pub const fn max_tile_payload(&self) -> usize {
        let mtu = match self.max_datagram_size {
            Some(m) => m.0 as usize,
            None => DEFAULT_MAX_DATAGRAM_SIZE as usize,
        };
        let available = mtu.saturating_sub(TILE_MTU_OVERHEAD_BYTES);
        if available < MAX_TILE_PAYLOAD {
            available
        } else {
            MAX_TILE_PAYLOAD
        }
    }
}
