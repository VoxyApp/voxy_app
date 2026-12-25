/// Геометрия тайла VoxyTile: 32x16 пикселей (0 вертикального паддинга на 2K и 4K).
pub const TILE_W: usize = 32;
pub const TILE_W_U16: u16 = TILE_W as u16;
pub const TILE_W_SHIFT: u32 = 5; // 1 << 5 == 32

pub const TILE_H: usize = 16;
pub const TILE_H_U16: u16 = TILE_H as u16;
pub const TILE_H_SHIFT: u32 = 4; // 1 << 4 == 16

/// Число пикселей в одном тайле (32 * 16 = 512).
pub const TILE_PIXELS: usize = TILE_W * TILE_H;
/// Размеры chroma-плоскости в режиме 4:2:0 (16x8 = 128 отсчётов на канал).
pub const TILE_CHROMA_W: usize = TILE_W / 2;
pub const TILE_CHROMA_H: usize = TILE_H / 2;
pub const TILE_CHROMA_PIXELS: usize = TILE_CHROMA_W * TILE_CHROMA_H;

/// Сырой размер распакованного тайла YCoCg-R 4:4:4 (512 * 3 = 1536 Б).
pub const TILE_RAW_444_BYTES: usize = TILE_PIXELS * 3;
/// Сырой размер распакованного тайла YCoCg-R 4:2:0 (512 + 128 + 128 = 768 Б).
/// Гарантированно помещается в любой реальный MTU без квантизации и LZ4.
pub const TILE_RAW_420_BYTES: usize = TILE_PIXELS + TILE_CHROMA_PIXELS * 2;
/// Запас scratch-буфера под LZ4-сжатие worst-case для 1536 Б входа.
pub const TILE_COMPRESSED_SCRATCH_BYTES: usize = 2048;

/// Порог быстрого пропуска 4:4:4 по числу «сложных» внутренних пикселей (из 31 * 15 = 465).
pub const FAST_SKIP_444_NOVEL_THRESHOLD: u16 = 410;

/// Размеры битово-упакованного 4:2:0 тайла 32x16 (Y=5 бит, Co=4 бита, Cg=4 бита):
/// Y: 512 * 5 / 8 = 320 Б; Co: 128 / 2 = 64 Б; Cg: 128 / 2 = 64 Б -> ровно 448 Б.
/// Два таких тайла гарантированно влезают в одну датаграмму 1034 Б (2 * (448 + 6) = 908 Б).
pub const TILE_PACKED_Y_BYTES: usize = (TILE_PIXELS * 5) / 8;
pub const TILE_PACKED_CHROMA_BYTES: usize = TILE_CHROMA_PIXELS / 2;
pub const TILE_PACKED_420_BYTES: usize = TILE_PACKED_Y_BYTES + TILE_PACKED_CHROMA_BYTES * 2;

/// Выравнивание слотов пула кадров под кэш-линию / SIMD.
pub const ALIGN_BYTES: usize = 64;

/// Число слотов в пуле захвата и пуле декодирования.
pub const CAPTURE_POOL_SLOTS: usize = 3;
pub const DECODE_POOL_SLOTS: usize = 3;

/// Максимум тайлов 32x16 для 1080p (60 * 68 = 4080, выровнено до кратности 64).
pub const MAX_TILES_1080P: usize = 4096;
/// Максимум тайлов 32x16 для 4K (120 * 135 = 16200, выровнено до кратности 64).
pub const MAX_TILES_4K: usize = 16384;
/// Число u64-слов в битовой маске для 4K (16384 / 64 = 256 слов = 2048 Б на стеке).
pub const TILE_MASK_WORDS_4K: usize = MAX_TILES_4K / 64;

/// Битовые лимиты 4-байтного подзаголовка VoxyTile (11 + 4 + 2 + 7 + 8 = 32 бита):
/// [frame_id: 11 | epoch: 4 | mode: 2 | tile_x: 7 | tile_y: 8]
pub const FRAME_ID_MASK: u16 = 0x07FF; // 11 бит: 0..=2047 (~34 сек @ 60 FPS)
pub const MEDIA_EPOCH_MASK: u8 = 0x0F; // 4 бита: 0..=15
pub const TILE_MODE_MASK: u8 = 0x03; // 2 бита: 0..=3
pub const TILE_X_MAX: u8 = 0x7F; // 7 бит: 0..=127 (до 4096 px при TILE_W = 32)
pub const TILE_Y_MAX: u8 = u8::MAX; // 8 бит: 0..=255 (до 4096 px при TILE_H = 16)

/// Размеры сетевых заголовков и micro-batching.
pub const DATAGRAM_HEADER_BYTES: usize = 16;
pub const TILE_SUBHEADER_BYTES: usize = 4;
pub const TILE_BATCH_LEN_BYTES: usize = 2;
/// Накладные расходы на один тайл внутри батч-датаграммы: TileSubheader(4) + payload_len(2).
pub const TILE_BATCH_ENTRY_OVERHEAD: usize = TILE_SUBHEADER_BYTES + TILE_BATCH_LEN_BYTES;
/// Полный резерв под DatagramHeader + 1 запись батча.
pub const TILE_MTU_OVERHEAD_BYTES: usize = DATAGRAM_HEADER_BYTES + TILE_BATCH_ENTRY_OVERHEAD;
/// Безопасный стартовый MTU в UdpAeadTransport до завершения DPLPMTUD.
pub const DEFAULT_MAX_DATAGRAM_SIZE: u16 = 1050;
/// Верхний потолок payload одного тайла (для IPv6 min MTU / QUIC / AEAD).
pub const MAX_TILE_PAYLOAD: usize = 1100;

/// Максимум объединённых DirtyRect за один кадр загрузки в GPU (защита Mali AFBC / Adreno UBWC).
pub const MAX_DIRTY_RECTS: usize = 8;

/// Пороги Rolling Intra-Refresh (число кадров на 1 полный проход после последней активности).
pub const RIR_DIVISOR_HIGH: u16 = 60;
pub const RIR_DIVISOR_MEDIUM: u16 = 120;
pub const RIR_DIVISOR_POTATO: u16 = 240;

/// Параметры гистерезиса AdaptiveController (VoxyTile <-> H264Hw).
pub const ADAPTIVE_FAST_DIRTY_PERMILLE: u16 = 700;
pub const ADAPTIVE_FAST_HOLD_MS: u32 = 120;
pub const ADAPTIVE_NORM_DIRTY_PERMILLE: u16 = 400;
pub const ADAPTIVE_NORM_HOLD_MS: u32 = 350;
pub const ADAPTIVE_BACK_DIRTY_PERMILLE: u16 = 150;
pub const ADAPTIVE_BACK_HOLD_MS: u16 = 1500;

/// Профили энергоэффективности (лимиты потоков и энтропийные пороги ухода в HW-кодек).
pub const PARALLEL_MIN_DIRTY_DESKTOP: u16 = 128;
pub const PARALLEL_MIN_DIRTY_MOBILE_BALANCED: u16 = 256;
pub const MOBILE_BALANCED_WORKERS: u8 = 2;
pub const MOBILE_ECO_WORKERS: u8 = 1;

pub const ENTROPY_MIN_DIRTY_DESKTOP: u16 = 128;
pub const ENTROPY_MIN_DIRTY_MOBILE: u16 = 64;
pub const ENTROPY_HW_PERMILLE_DESKTOP: u16 = 250;
pub const ENTROPY_HW_PERMILLE_MOBILE_BALANCED: u16 = 220;
pub const ENTROPY_HW_PERMILLE_MOBILE_ECO: u16 = 200;

/// Максимум промилле (100.0%).
pub const PERMILLE_MAX: u16 = 1000;

/// Размер сериализованного VideoReceiverReport: Identity(6) + 3 * u16 + reserved(2).
pub const VIDEO_RECEIVER_REPORT_BYTES: usize = 14;

/// Потолок wire-размера одного кадра VoxyTile до раннего прерыва и передачи кадра в H264Hw.
/// 4K IDE (4:4:4) укладывается в ~1.6 МБ, 1080p IDE — в ~420 КБ, а фото-браузер (2.4–4.2 МБ) прерывается заранее.
pub const MAX_VOXY_WIRE_BYTES_DESKTOP: u32 = 2048 * 1024;
pub const MAX_VOXY_WIRE_BYTES_MOBILE_BALANCED: u32 = 1024 * 1024;
pub const MAX_VOXY_WIRE_BYTES_MOBILE_ECO: u32 = 768 * 1024;
