# Voxy Video Pipeline Manifest (`lib_media`, v1.8)

> **Статус:** Production Video Specification (v1.8 — синхронизировано с [`architecture.md`](./architecture.md))
>
> **Область:** `lib_media` (Video Pipeline) поверх `lib_transport` (`StreamTransport` + `DatagramTransport`) с интеграцией в декларативный `MediaController` (`GraphSchema`) и GPU-рендером в `voxy_app` через `egui_glow` (OpenGL 3.3 / WebGL2).

_(Общие типы `Ssrc`, `Slot`, `Identity`, NewType-обёртки, `RegisterTrack`/`UnregisterTrack`, `PreInitPolicy`, `MediaRangeRequest`, `AvSyncAnchor`, `TransportStatsSnapshot`, маппинг на транспорт и поэтапная дорожная карта вынесены в [`architecture.md`](./architecture.md).)_

**Инженерные инварианты:**

- **Zero-Alloc, `const`-First и `consts.rs`:** 0 аллокаций в hot path после прогрева потока; все магические числа (пороги гистерезиса, размеры пулов, тайлов, лимиты RIR и ABR) вынесены в `video/consts.rs` (с комментариями) или `VideoConfig`; таблицы и расчёты — через `const fn`.
- **Бинарные форматы и строгие NewType-обёртки:** в интерфейсах используются `Identity`, `MediaEpoch`, `FrameId`, `GopId`, `Pixels`, `Stride`, `BitrateKbps`, `Permille`, `Millis`, `Micros`, `MaxDatagramSize` и `Option<T>` вместо «магических нулей».
- **Масштабирование до 2K / 4K (базовый минимум — 1080p @ 60 FPS):** целевой минимум производительности — 1080p60, но структуры данных (`TileDirtyMask`, пулы, шейдеры) сразу проектируются с поддержкой **1440p (2K)** и **2160p (4K)**.
- **Контролируемый `unsafe` и многопоточность по бенчмаркам:** `unsafe` (SIMD `diff.rs`/`ycocg.rs`, выровненные пулы) и распараллеливание обработки тайлов по ядрам (`rayon` или выделенный worker-pool на 2K/4K) применяются **только** при доказанном Criterion-бенчмарком преимуществе и полном покрытии тестами.
- **Изоляция, `FxHashMap` и приоритет голоса:** видео работает на выделенных push-воркерах; внутренние таблицы потоков используют `FxHashMap` и битовые маски; аудио (`Opus`) и `VideoControl` всегда резервируют полосу первыми.
- **Серверный `Identity`, Pre-Init и E2EE:** пайплайн стартует мгновенно под `NonceIdentity` с `PreInitPolicy::KeepLatestKey`, после `TrackRegisteredResponse` атомарно подменяет `Identity` и первым делом дренирует pre-init буфер; при SFrame E2EE шифруется строго payload.

## 1. Целевые бюджеты производительности (базовый минимум 1080p @ 60 FPS; масштабирование до 2K / 4K)

Бюджет одного кадра при 60 FPS: **16.66 мс**.
Расход памяти на 1 активный 1080p-поток: **RX 15–20 МБ**, **TX 25–30 МБ** (для 4K масштабируется пропорционально размеру кадра при неизменных `0` аллокаций в hot path).

| Этап пайплайна (1080p60)                          | Целевое время  | Целевой CPU  | Аллокации (hot path)                      |
| :------------------------------------------------ | :------------- | :----------- | :---------------------------------------- |
| Захват (DXGI / MF / PipeWire / WebCodecs)         | 0.3 – 1.0 мс   | < 0.5%       | **0** (запись в `CapturePool`)            |
| `VoxyTile`: SIMD-diff (32×32, 2040 тайлов)        | 0.30 – 0.45 мс | < 0.5%       | **0** (стековая маска `TileDirtyMask`)    |
| `VoxyTile`: `BGRA -> YCoCg-R` + LZ4 (1–40 тайлов) | 0.1 – 1.2 мс   | 0.5 – 1.5%   | **0** (`TileScratch` на воркер)           |
| `H264Hw`: аппаратный энкод (NVENC/QSV/MF/VT)      | 2.0 – 5.0 мс   | 1.0 – 2.0%   | **0** (кольцевой `BytesMut`-слаб)         |
| Транспорт (пакетизация / GOP Uni-Stream)          | < 0.05 мс      | < 0.1%       | **0** (без `FrameAssembler`)              |
| Декодирование (`VoxyTile` / `H264Hw`)             | 0.2 – 3.0 мс   | 0.5 – 1.5%   | **0** (`TileShadowBuffer` / `DecodePool`) |
| GPU Upload (`tex_sub_image_2d`) + шейдер          | 0.2 – 0.5 мс   | < 0.2%       | **0** (раздельные плоскости)              |
| **Итого glass-to-glass (без сети)**               | **8 – 20 мс**  | **1.5 – 4%** | **0 байт/кадр**                           |

## 2. Транспортная модель (MoQ-паттерн поверх `lib_transport`)

Работает одинаково поверх `Quic`, `WsUdp`, `WsOnly` и `LocalLoopbackTransport`:

- **Датаграммы (`DatagramTransport`):** `Voice` и `VoxyTile` (1 тайл = 1 датаграмма, `forward_raw` на SFU по зарегистрированному `Identity`).
- **`VideoControl` (`StreamKind::Control`):** бинарный сигналинг (`RegisterTrack`, `UnregisterTrack`, `PLI`, `CodecSwitch`, `SlotVideoMeta`, `VideoReceiverReport`, `VideoPausedByBandwidth`, `AvSyncAnchor`).
- **`VideoSync(Identity, GopId)` (`StreamKind::VideoGop`, 1 Uni-Stream = 1 GOP):** `H264Hw` или `Passthrough`. При отставании `> config.gop_max_lag` или миграции — `send.reset(StreamErrorCode::GOP_STALE)` и новый GOP с IDR.
- **`MediaRange` (`StreamKind::MediaRange`):** прогрессивная подгрузка и перемотка видеофайлов по `ContentHash` + `ByteOffset`.

### Бинарный видео-подзаголовок `VoxyTile` (4 байта после 16-байтного `DatagramHeader`)

- `[frame_id: FrameId (12b) | epoch: MediaEpoch (4b)]` (2 байта LE) + `[tile_x: u8]` + `[is_420: 1b | tile_y: 7b]` (2 байта) — поддерживает сетку до `255 × 127` тайлов (8160 × 4064 px, с запасом покрывает **4K**).
- **Динамический лимит MTU:** `min(dgrams.max_datagram_size().as_usize() - consts::TILE_HEADER_OVERHEAD, consts::MAX_TILE_PAYLOAD)`.

## 3. Архитектура трёх видеорежимов

1. **`VoxyTile` (`0x01`) — экран, код, UI:** тайл `32×32` (`consts::TILE_SIZE`), паддинг до кратности 32 (1080p: `60×34 = 2040`, 1440p: `80×45 = 3600`, 4K: `120×68 = 8160`). SIMD-diff с ранним выходом, целочисленный `BGRA -> YCoCg-R 4:4:4` + `lz4_flex` с автоматическим fallback в `4:2:0` при превышении лимита MTU, Rolling Intra-Refresh (RIR). На 2K/4K при большом числе грязных тайлов (`> consts::PARALLEL_TILE_THRESHOLD`) кодирование может распараллеливаться по ядрам (`rayon` / worker-pool), если бенчмарк подтверждает выигрыш.
2. **`H264Hw` (`0x02`) — камера, игры, видео:** Media Foundation / VA-API / NVENC / VideoToolbox / WebCodecs (+ `openh264` / `VoxyTile` fallback), без B-фреймов, `Annex-B`, `SPS/PPS` перед IDR, 1 GOP = 1 Uni-стрим.
3. **`Passthrough` (`0x03`) — Watch Together:** `FileDemux` поверх `RangeReader` (`AsyncRead + AsyncSeek`) для локальных файлов и `MediaRange` (перемотка через `recv.stop(StreamErrorCode::SEEK_ABORT)` + новый `ByteOffset`), синхронизация позиции через `SyncEngine` (`LatestWins`), в группах — только через SFU.
4. **`AdaptiveController`:** гистерезис `VoxyTile <-> H264Hw` на `Permille` и `Millis` (пороги в `consts.rs` / `VideoConfig`).

## 4. Адаптивный битрейт (ABR) и SFU Simulcast

- **Телеметрия:** `TransportTelemetry::stats_snapshot()` (`Option<CwndBytes>`, `Option<BitrateKbps>`, `rtt`, `min_rtt`, `max_datagram_size`) + `VideoReceiverReport` (`loss: Permille`, `jitter: Millis`, `rtt_echo: Millis`).
- **`BitrateController` (AIMD):** целочисленный расчёт `video_budget`, гистерезис `QualityTier`: `Ultra` (2K/4K, если включено в `VideoConfig` и хватает канала), `High` (1080p60), `Medium` (1080p30), `Low` (720p30), `Potato` (480p15).
- **SFU Simulcast:** отправитель регистрирует 2 серверных `Slot` (`high_slot` и `low_slot`) и связывает их через `SlotVideoMeta`. SFU переключает подписку слабого зрителя на ближайшем новом GOP-стриме.

## 5. Планируемая структура файлов и ключевые структуры

```text
lib_media/src/video/
├── mod.rs, consts.rs, config.rs, format.rs, pool.rs
├── tile/{mod.rs, ycocg.rs, diff.rs, rir.rs, codec.rs}
├── hw/{mod.rs, mf.rs, vaapi.rs, webcodecs.rs}
├── adaptive.rs, bitrate.rs, passthrough.rs, nodes.rs
└── transport/{mod.rs, packet.rs, gop_stream.rs}

voxy_app/src/ui/video/{mod.rs, shader.rs, mailbox.rs, plane.rs}
```

```rust
// Все константы живут в video/consts.rs с комментариями:
pub const TILE_SIZE: usize = 32;
pub const TILE_PIXELS: usize = TILE_SIZE * TILE_SIZE; // 1024
pub const MAX_TILES_4K: usize = 8192;                 // 4K (3840x2176) = 120*68 = 8160 <= 8192
pub const DIRTY_MASK_WORDS: usize = MAX_TILES_4K / 64; // 128 * 8 = 1 КБ на стеке (покрывает 1080p/2K/4K)

pub struct VideoFrameMeta {
    pub width: Pixels,
    pub height: Pixels,
    pub padded_width: Pixels,
    pub padded_height: Pixels,
    pub stride: Stride,
    pub format: PixelFormat,
    pub color_space: ColorSpace,
    pub epoch: MediaEpoch,
    pub timestamp: Micros,
    pub identity: Identity,
}

pub struct TileDirtyMask {
    pub bits: [u64; consts::DIRTY_MASK_WORDS], // 1 КБ на стеке, 0 аллокаций до 4K
    pub dirty_count: u16,
}

pub struct TileScratch {
    pub y: [u8; consts::TILE_PIXELS],
    pub co: [u8; consts::TILE_PIXELS],
    pub cg: [u8; consts::TILE_PIXELS],
    pub compressed: [u8; consts::TILE_SCRATCH_COMPRESSED_LEN],
}
```

- **Бесшовное переключение `H264Hw → VoxyTile`:** `DualGpuVideoPlane` держит `nv12_tex` и `ycocg_tex`; шейдер рисует последний `NV12`-кадр, пока `TileShadowBuffer::filled_tiles` не соберёт все тайлы нового `MediaEpoch`.

## 6. Тестирование и Criterion-бенчмарки

- **Unit- и стресс-тесты:** пулы (`pool_alignment_64b`, `pool_exhaustion_backpressure`, `pool_resize_no_leak`), `VoxyTile` (`ycocg_scalar_vs_simd_exact`, `odd_resolutions_padding` включая 1080p/2K/4K, `tile_diff_single_pixel`, `tile_mtu_worst_case_noise`, `tile_420_shadow_upscale`, `rir_full_convergence`, `parallel_tile_encode_matches_serial`), транспорт (`epoch_stale_packet_drop`, `pre_init_buffer_flushes_first_on_track_registered`, `malformed_packet_safety`), гистерезис/ABR/Passthrough (`hysteresis_*`, `range_reader_seek_moov`, `abr_*`), Zero-Alloc Guard (1000 кадров → 0 аллокаций).

| Бенчмарк (`benches/video_bench.rs`)              | Сценарий                                                       | Целевое время        |
| :----------------------------------------------- | :------------------------------------------------------------- | :------------------- |
| `pool/acquire_and_drop`                          | Получение слота `VideoFramePool` + `Drop`                      | **< 40 ns**          |
| `diff/1080p_static` / `diff/4k_static`           | Полный проход (SIMD; для 4K сравнение single vs parallel)      | **< 450 µs** / замер |
| `ycocg/tile_32x32_444` / `420`                   | `BGRA -> YCoCg-R` (1024 пикселя, SIMD)                         | **< 2.0 / 2.5 µs**   |
| `tile_lz4/encode_ui_text` / `encode_photo`       | Сжатие тайла UI / сложного тайла с 4:2:0 fallback              | **< 5.0 / 12.0 µs**  |
| `tile_lz4/decode_ui_text` / `decode_420_upscale` | Распаковка в `TileShadowBuffer`                                | **< 2.5 / 3.0 µs**   |
| `e2e/voxy_tile_tick_20_dirty`                    | Полный тик 1080p (diff + encode + packetize + decode + shadow) | **< 650 µs**         |

## 7. Дорожная карта реализации

Поэтапная дорожная карта (`M1`–`M6`) находится в едином манифесте: [`architecture.md`](./architecture.md#4-поэтапная-дорожная-карта-zero-refactor-plan).
