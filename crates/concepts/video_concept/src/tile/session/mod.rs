mod decoder;
mod encoder;
mod header;
mod plan;
#[cfg(not(target_arch = "wasm32"))]
mod pool;
mod priority;
mod region;
mod screen;
mod stream;
#[cfg(test)]
mod stream_tests;
mod strips;
#[cfg(test)]
mod tests;

pub use decoder::TileDecoderSession;
pub use encoder::TileEncoderSession;
pub use header::FrameHeader;
pub use region::{
    OwnerMap, RegionAgent, RegionConfig, RegionGen, RegionId, RegionLayout, RegionMode,
    RegionPacketRef, RegionReport, RegionTick, TileRect,
};

#[cfg(not(target_arch = "wasm32"))]
use strips::StripCtx;

use crate::control::{EarlyAbortReason, FrameEncodeStats};
use crate::format::VideoCodecId;
use crate::tile::TileDecodeError;
use crate::tile::batch::TileBatchError;
use crate::types::{FrameId, MediaEpoch, Millis};
use lib_utils::time::Duration;

pub(super) const HW_PROBE_INTERVAL_MS: u32 = 250;
pub(super) const HW_PROBE_MAX_TILES: usize = 128;
/// Доля бюджета кадра, гарантированная досылке точной картинки.
pub(super) const REPEAT_QUOTA_DIVISOR: usize = 4;
/// Кадр тяжелее стольких бюджетов: картинки шлём в половинном разрешении.
pub(super) const HALF_PHOTOS_BUDGETS: usize = 2;
/// Тяжелее этого: в половинном разрешении идёт всё.
pub(super) const HALF_ALL_BUDGETS: usize = 6;
/// Сколько раз повторить изменённый тайл и через какую паузу после отправки.
pub(super) const REPEAT_COUNT: u8 = 1;
pub(super) const REPEAT_DELAY_MS: u32 = 200;
/// Если текущей эпохи не видно так долго, принимаем любую (защита от переполнения 4 бит).
pub(super) const EPOCH_TIMEOUT_MS: u64 = 2_000;

pub const FRAME_VERSION: u8 = 1;
pub const FRAME_FLAG_KEYFRAME: u8 = 0x01;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodedFrame {
    pub is_keyframe: bool,
    pub frame_id: FrameId,
    pub epoch: MediaEpoch,
    pub width: u16,
    pub height: u16,
    pub decoded_tiles: usize,
    pub stale_epoch: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct EncodeOptions {
    pub dt: Millis,
    pub hw_available: bool,
    pub force_420: bool,
    pub enable_rir: bool,
    pub enable_copy_rect: bool,
    pub force_keyframe: bool,
    /// Лимит wire-байт на один кадр (None = без ограничения).
    /// Непоместившиеся тайлы остаются в `pending` и уходят в следующих кадрах.
    pub max_frame_wire_bytes: Option<u32>,
}

/// Расчёт бюджета одного кадра в байтах из целевого битрейта (kbps) и длительности кадра.
#[inline]
pub const fn wire_budget_for_dt(bitrate_kbps: u32, dt: Millis) -> u32 {
    // kbps * 1000 / 8 * dt_ms / 1000 = kbps * dt_ms / 8
    ((bitrate_kbps as u64 * dt.0 as u64) / 8) as u32
}

#[derive(Debug, Clone, Copy)]
pub struct FrameReport {
    pub is_keyframe: bool,
    pub frame_id: FrameId,
    pub epoch: MediaEpoch,
    pub diff_dirty: u16,
    pub rir_step: u16,
    pub rir_idle: bool,
    pub copy_moves: usize,
    pub payload_bytes: usize,
    pub stats: FrameEncodeStats,
    pub active_codec: VideoCodecId,
    pub switched_to: Option<VideoCodecId>,
    pub early_abort: Option<EarlyAbortReason>,
    pub hw_bypassed: bool,
    pub diff_time: Duration,
    pub enc_time: Duration,
    pub pending_remaining: u16,
    /// Кадр не кодировался: канал ещё не отдал долг за прошлые. `prev` не менялся.
    pub skipped: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionDecodeError {
    EmptyFrame,
    UnsupportedVersion(u8),
    TruncatedFrame,
    /// Размер кадра не совпадает с shadow: создайте новый и повторите этот же кадр.
    ResolutionMismatch {
        width: u16,
        height: u16,
    },
    InvalidMovesRecord,
    InvalidStrip,
    MovesOutOfBounds,
    Batch(TileBatchError),
    Tile(TileDecodeError),
}
