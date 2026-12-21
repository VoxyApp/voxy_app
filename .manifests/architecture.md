# Единый архитектурный манифест Voxy (`lib_transport` + `lib_media` + `voxy_app`)

> **Версия:** 2.5 (Unified, Phased, Strict NewTypes, `Option`-Clean, `consts.rs`, `FxHashMap`, 1080p–4K)
>
> **Назначение:** единая точка входа, замороженный контракт между видеопайплайном, серверным `SyncEngine` и транспортным слоем, правила стыковки и общая дорожная карта.
>
> **Детальные спецификации:**
> * Транспортный уровень: [`voxy_transport.md`](./voxy_transport.md) (v1.9)
> * Видеопайплайн и рендер: [`voxy_video.md`](./voxy_video.md) (v1.8)
>
> **Таргеты:** Native (`tokio`, `quinn`/`wtransport`, `wtx`, `UdpSocket`, OpenGL 3.3) + `wasm32-unknown-unknown` (`WebTransport`, `web_sys::WebSocket`, WebCodecs, WebGL2)

---

## 1. Общие инженерные инварианты

1. **Zero-Alloc & `const`-First:** после прогрева потоков — `0` аллокаций в критическом пути обоих модулей (пулы кадров `CapturePool`/`DecodePool`, стековые маски `TileDirtyMask`, slab-буфер, `forward_raw` без копирования). Все конструкторы, конвертеры (`to_le_bytes`/`from_le_bytes`), расчёты размеров и таблиц максимально выносятся в `const fn`.
2. **Никаких сырых примитивов и «магических нулей»:** все идентификаторы, смещения, размеры, метрики и коды ошибок оборачиваются в `#[repr(transparent)]` NewType-обёртки. Отсутствие значения всегда выражается через `Option<T>`, а не через `0`. На проводе используются компактные фиксированные бинарные форматы (`little-endian`, zero-copy парсинг).
3. **Никаких магических чисел (`consts.rs` + Config):** все таймауты, пороги гистерезиса, размеры окон, лимиты буферов и дефолты MTU выносятся либо в выделенный модуль `consts.rs` (с комментарием обоснования каждой константы), либо в структуры конфигурации (`TransportConfig` / `VideoConfig`).
4. **`FxHashMap` и битовые маски:** поскольку все ключевые ID (`Identity`, `SessionId`, `UdpSessionId`, `MuxId`) контролируются сервером, вместо стандартного `HashMap` везде используется `FxHashMap` (и `FxHashSet`), а где возможно — плотные битовые маски (`u64` / `[u64; N]`, например для подписок в комнате и грязных тайлов).
5. **Контролируемый `unsafe` и многопоточность по бенчмаркам:** `unsafe` (SIMD, выровненные пулы, zero-copy касты) и распараллеливание по ядрам (`rayon` или выделенный worker-pool для 2K/4K тайлов) допустимы **только** при доказанном Criterion-бенчмарком преимуществе над базовой версией, наличии комментария `// SAFETY:` и полном покрытии тестами (включая Miri / fuzzing).
6. **Целочисленная арифметика:** вся логика управления, ABR, гистерезиса, пейсинга и `YCoCg-R` работает на целых числах (`Permille(u16)`, `Millis(u32)`, `BitrateKbps(u32)`).
7. **Жёсткий приоритет голоса и управления:** аудио (`Opus`) и служебные потоки (`Control`, `Sync`, `StreamedResponse`, `WINDOW_UPDATE`, `RESET`) всегда идут в приоритетной очереди (`high_tx` / `audio_rx`) и резервируют полосу первыми; видео (`VoxyTile`, `VideoGop`) и файлы (`MediaRange`) занимают только оставшийся бюджет (`bulk_tx` / `video_rx`).
8. **Единая семантика и `MaybeSend + MaybeSync`:** бизнес-логика, `lib_media`, `SyncEngine` и SFU параметризуются трейтами `<S: StreamTransport, D: DatagramTransport + Clone>` (или `AdaptiveTransport` поверх `StateHandle` из `lib_utils`) и собираются под Native и `wasm32-unknown-unknown`.
9. **Серверный контроль `Identity(Ssrc, Slot)` и анти-флуд:** сервер единолично выдаёт `Identity` при регистрации дорожки; любые датаграммы и стримы с незарегистрированным `Identity` молча отбрасываются на сервере (0 байт в ответ).
10. **Задел под E2EE (SFrame-подход):** метаданные роутинга (`Identity`, `MediaEpoch`, `GopId`, `DatagramHeader`) всегда остаются открытыми для zero-copy `forward_raw` на SFU; шифруется строго payload (при выставленном бите `encrypted` в `DatagramFlags`).

---

## 2. Замороженный контракт (Phase 0)

Эти типы и трейты фиксируются **до начала реализации** (в общем крейте или корне `lib_transport`), чтобы локальное видео из Фазы 1 без единой правки заработало поверх реальной сети в Фазе 2.

### 2.1. Базовая адресация (`Ssrc`, `Slot`, `Identity`)

```rust
#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, Hash)]
pub struct Ssrc(pub u32);

impl Ssrc {
    pub const fn to_le_bytes(&self) -> [u8; 4] { self.0.to_le_bytes() }
    pub const fn from_le_bytes(bytes: [u8; 4]) -> Self { Self(u32::from_le_bytes(bytes)) }
}

/// Канал (трек) внутри одного отправителя: позволяет пользователю стримить
/// несколько независимых аудио/видео-дорожек. Выдаётся сервером при регистрации.
#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, Hash)]
pub struct Slot(pub u16);

impl Slot {
    pub const fn as_u16(&self) -> u16 { self.0 }
    pub const fn to_le_bytes(&self) -> [u8; 2] { self.0.to_le_bytes() }
    pub const fn from_le_bytes(bytes: [u8; 2]) -> Self { Self(u16::from_le_bytes(bytes)) }
}

#[derive(Debug, Default, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, Hash)]
pub struct Identity(pub Ssrc, pub Slot);

impl Identity {
    pub const SIZE: usize = 6;

    pub const fn to_le_bytes(&self) -> [u8; Self::SIZE] {
        let ssrc = self.0.to_le_bytes();
        let slot = self.1.to_le_bytes();
        [ssrc[0], ssrc[1], ssrc[2], ssrc[3], slot[0], slot[1]]
    }

    pub const fn from_le_bytes(b: [u8; Self::SIZE]) -> Self {
        Self(Ssrc::from_le_bytes([b[0], b[1], b[2], b[3]]), Slot::from_le_bytes([b[4], b[5]]))
    }

    pub const fn try_from_slice(slice: &[u8]) -> Option<Self> {
        if slice.len() < Self::SIZE { return None; }
        Some(Self::from_le_bytes([slice[0], slice[1], slice[2], slice[3], slice[4], slice[5]]))
    }

    pub const fn ssrc(&self) -> Ssrc { self.0 }
    pub const fn slot(&self) -> Slot { self.1 }
    pub const fn with_slot(mut self, slot: Slot) -> Self { self.1 = slot; self }
    pub const fn with_ssrc(mut self, ssrc: Ssrc) -> Self { self.0 = ssrc; self }
}
```

### 2.2. Строгие NewType-обёртки (ноль сырых примитивов)

Все обёртки `#[repr(transparent)]`, `Copy`, с `const fn to_le_bytes` / `from_le_bytes`:

* **Идентификаторы:** `NonceIdentity(u64)`, `SessionId(u64)`, `UdpSessionId(u32)` (31 бит), `MuxId(u32)`, `GopId(u32)`, `TopicId(u64)`, `SyncGroupId(u16)`.
* **Версионирование, счётчики и смещения:** `ProtocolVersion(u16)`, `CapabilityFlags(u64)`, `MigrationEpoch(u32)`, `MediaEpoch(u8)` (4 бита `0..15`), `FrameId(u16)` (12 бит), `SeqNum(u16)`, `CtrlSeq(u64)`, `PacketNum(u64)`, `SyncOffset(u64)`, `ByteOffset(u64)`.
* **Размеры и геометрия:** `MaxDatagramSize(u16)`, `PayloadLen(u16)`, `CwndBytes(u32)`, `ByteLen(u64)`, `Pixels(u16)`, `Stride(u16)`.
* **Время и метрики:** `Millis(u32)`, `Micros(u64)`, `BitrateKbps(u32)`, `Permille(u16)` (`0..=1000`).
* **Коды ошибок стримов (`StreamErrorCode(u32)`):** константы в `consts.rs` (`GOP_STALE`, `FLOW_CONTROL_ERROR`, `SEEK_ABORT`, `MIGRATION_SWITCH`, `UNREGISTERED_IDENTITY`).
* **Криптография и хэши:** `ContentHash([u8; 32])` (`BLAKE3`), `ResumeSecret([u8; 32])` (скрытый `Debug`), `AuthTag([u8; 32])`.

### 2.3. Точная бинарная раскладка `DatagramHeader` (16 байт) и телеметрия

```text
Offset  Size  Field
0..6    6 B   identity: Identity (Ssrc: u32 LE + Slot: u16 LE)
6..10   4 B   timestamp: Millis (u32 LE)
10..12  2 B   seq: SeqNum (u16 LE)
12..14  2 B   payload_len: PayloadLen (u16 LE)
14..15  1 B   dtype: DatagramType (u8)
15..16  1 B   flags: DatagramFlags (u8: bit0=multi_tile, bit1=key_tile, bit2=encrypted)
```

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DatagramType {
    Voice = 0,            // Opus аудио (высший приоритет)
    VoxyTile = 1,         // Одиночный или склеенный тайл видео (MTU-ограничен)
    TransportPing = 2,    // NAT keepalive / UDP-проба
    Feedback = 3,         // Быстрый RTT/Loss Feedback
    Ephemeral = 4,        // Latest-wins данные: курсоры, выделения, индикатор печати
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum StreamKind {
    Control = 0x01,          // Bi-Stream: Signaling, VideoControl (high_tx)
    VideoGop = 0x02,         // Uni-Stream: VideoSync (1 GOP = 1 Stream, bulk_tx)
    Sync = 0x03,             // Bi-Stream: серверный SyncEngine с SyncOffset (high_tx)
    StreamedResponse = 0x04, // Uni/Bi-Stream: генерация текста/логов с мгновенным flush (high_tx)
    MediaRange = 0x05,       // Bi/Uni-Stream: файлы и видео с ContentHash + ByteOffset (bulk_tx)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TransportStatsSnapshot {
    pub rtt: Millis,
    pub min_rtt: Millis,
    pub cwnd: Option<CwndBytes>,           // None если недоступно (WS)
    pub pacing_rate: Option<BitrateKbps>,  // None если недоступно (WS)
    pub max_datagram_size: MaxDatagramSize,
}
```

### 2.4. Жизненный цикл дорожек, `SyncEngine`, `MediaRange` и A/V Sync

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PreInitPolicy {
    Drop = 0,           // Отбрасывать до инициализации (голос, курсоры)
    KeepLatestKey = 1,  // Держать последний IDR / ключевое состояние (H264Hw / VoxyTile)
    BufferQueue = 2,    // Копить события в ограниченной очереди (SyncEngine, кооперация)
}

pub struct RegisterTrackRequest {
    pub nonce_identity: NonceIdentity,
    pub stream_kind: StreamKind,
    pub pre_init: PreInitPolicy,
}

pub struct TrackRegisteredResponse {
    pub nonce_identity: NonceIdentity,
    pub identity: Identity,
}

pub struct UnregisterTrackRequest {
    pub identity: Identity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SyncMode {
    LatestWins = 0,   // Последнее состояние + SyncOffset (позиция плеера, статус)
    AppendLog = 1,    // Упорядоченный лог по SyncOffset (чат, StreamedResponse)
    SequencedOps = 2, // Операции/патчи + снапшоты (совместный код, текст, диаграммы)
}

pub struct SyncStreamHeader {
    pub topic_id: TopicId,
    pub mode: SyncMode,
    pub offset: SyncOffset,
}

pub struct MediaRangeRequest {
    pub content_id: ContentHash,
    pub offset: ByteOffset,
    pub length: Option<ByteLen>,
}

#[repr(C)]
pub struct AvSyncAnchor {
    pub sync_group_id: SyncGroupId,
    pub identity: Identity,
    pub media_timestamp: Micros,
    pub wall_clock: Millis,
}
```

### 2.5. Базовые трейты транспорта (`MaybeSend + MaybeSync`)

```rust
pub trait TransportTelemetry {
    fn stats_snapshot(&self) -> TransportStatsSnapshot;
}

/// Единая семантика стримов для QUIC, WsMux и LocalLoopbackTransport:
/// open_bi, open_uni, accept_bi, accept_uni, send.reset(StreamErrorCode), recv.stop(StreamErrorCode)
pub trait StreamTransport: MaybeSend + MaybeSync + 'static { /* ... */ }

/// Единый интерфейс датаграмм для QUIC, UdpAead, WsDatagramHandle и LocalLoopbackTransport
pub trait DatagramTransport: TransportTelemetry + MaybeSend + MaybeSync + 'static {
    fn max_datagram_size(&self) -> MaxDatagramSize;
    // send_datagram / receive_datagram / forward_raw (zero-copy для SFU)
}
```

### 2.6. Маппинг всех типов трафика на транспорт

| Канал / Тип трафика | Транспортный примитив | Очередь | Поведение на SFU / Сервере | Поведение при миграции / обрыве |
| :--- | :--- | :--- | :--- | :--- |
| **Аудио (`Opus`, любой `Slot`)** | `DatagramTransport` (`Voice`) | `high_tx` | `forward_raw` по битовой маске подписок | Атомарный свап `StateHandle`, grace period |
| **`Ephemeral` (курсоры)** | `DatagramTransport` (`Ephemeral`) | `high_tx` | `forward_raw` (0 копий, без хранения) | Атомарный свап |
| **`VoxyTile` (32×32, любой `Slot`)** | `DatagramTransport` (`VoxyTile`) | `bulk_tx` | `forward_raw` по битовой маске подписок | Атомарный свап, старые отсекаются по `MediaEpoch` |
| **`VideoControl` / `Signaling`** | `StreamTransport` (`Control`) | `high_tx` | Маршрутизация, выдача/снятие `Identity` | Replay-буфер (`consts::CTRL_REPLAY_FRAMES`) |
| **`SyncEngine` (`Sync`)** | `StreamTransport` (`Sync`) | `high_tx` | Сервер хранит состояние с `SyncOffset`, принимает батчи | Переоткрытие с `SyncOffset`; локальные правки уходят **батчем** |
| **`StreamedResponse`** | `StreamTransport` (`StreamedResponse`) | `high_tx` | Дозапись по `SyncOffset` (через `AppendLog`) | Переоткрытие с последнего принятого `SyncOffset` |
| **`VideoSync` (`H264Hw`)** | `StreamTransport` (`VideoGop`, 1 GOP = 1 Uni-Stream) | `bulk_tx` | Ретрансляция `Bytes` подписчикам `Identity` | **Не мигрирует:** `reset(GOP_STALE)` + новый GOP с IDR |
| **`MediaRange` (файлы/видео)** | `StreamTransport` (`MediaRange`) | `bulk_tx` | Отдача диапазона, backpressure через flow control | `reset()` + переоткрытие с `ByteOffset = bytes_received` |

---

## 3. Точки сквозной синхронизации слоёв

1. **Серверная выдача `Identity` (`NonceIdentity`) и Pre-Init буфер:** клиент запускает локальный пайплайн мгновенно под `NonceIdentity`, отправляет идемпотентный `RegisterTrackRequest`, буферизует критичные данные по `PreInitPolicy`, а после `TrackRegisteredResponse` атомарно подменяет `Identity` и **в первую очередь дренирует pre-init буфер**. При остановке шлёт `UnregisterTrackRequest`. Незарегистрированный трафик молча дропается сервером.
2. **Хендшейк возможностей:** `ProtocolVersion` и `CapabilityFlags` согласуются при открытии сессии.
3. **Серверный `SyncEngine` и оффлайн-батчинг:** сервер хранит состояние `TopicId` с `SyncOffset`; при обрыве или pre-init клиент копит правки и отправляет их **одним бинарным батчем** внутри `StreamKind::Sync`.
4. **Прогрессивное видео (`MediaRange` + `Passthrough`):** `FileDemux` работает поверх `RangeReader` (`AsyncRead + AsyncSeek`), поддерживая локальные файлы и удалённый `MediaRange` (перемотка через `recv.stop(StreamErrorCode::SEEK_ABORT)` + новый `ByteOffset`).
5. **Динамический MTU, телеметрия и `MediaEpoch`:** потолок тайла вычисляется из `dgrams.max_datagram_size()`; `BitrateController` читает `TransportTelemetry::stats_snapshot()`; `HealthMonitor` откладывает апгрейд транспорта после резкого downgrade ABR.

---

## 4. Поэтапная дорожная карта (Zero-Refactor Plan)

### Фаза 0: Заморозка контракта
* Вынести `consts.rs`, `MaybeSend`/`MaybeSync`, `Ssrc`, `Slot`, `Identity`, все NewType-обёртки, бинарный 16-байтный `DatagramHeader`, `StreamErrorCode`, `RegisterTrack`/`UnregisterTrack`, `PreInitPolicy`, `SyncStreamHeader`, `MediaRangeRequest`, `AvSyncAnchor`, `TransportStatsSnapshot` и трейты `StreamTransport` / `DatagramTransport` / `TransportTelemetry`.
* Реализовать минимальный **`LocalLoopbackTransport`** (in-memory каналы `tokio::sync::mpsc` + локальный мок-регистратор `Identity`).

### Фаза 1: Локальное видео (MVP без реальной сети)
* **M1 (GPU-рендер и пулы):** `CapturePool`/`DecodePool` (64B align, поддержка до 4K), `VideoMailbox`, `DualGpuVideoPlane`, GLSL-шейдер в `voxy_app` (`egui_glow`).
* **M2 (`VoxyTile` 32×32):** `diff.rs`, `ycocg.rs` (4:4:4 + 4:2:0 fallback), `rir.rs`, `VoxyTileEncoder/Decoder`, `TileShadowBuffer`.
* **Стыковка:** захват экрана → `VoxyTileEncoder` → **`LocalLoopbackTransport`** → `VoxyTileDecoder` → `VideoMailbox` → `egui_glow`.
* *Критерий готовности:* локальный экран (базовый минимум 1080p60) рисуется в `voxy_app`, 0 аллокаций/кадр, чёткий текст 4:4:4, < 1.5% CPU в статике.

### Фаза 2: Базовая сеть и первый реальный прогон видео
* **T1 (Ядро и телеметрия):** `DatagramSender` со slab-буфером, `forward_raw`, `send_voxy_tile`, `max_datagram_size()`, `TransportTelemetry` (QUIC), **`ChaosTransport`**, серверный `FxHashMap`-реестр `Identity` (анти-флуд drop).
* **T2a (`WsMux` MVP):** runtime-агностичный `ws_mux` (5-байтный бинарный фрейм, `OPEN_*`, `DATA`, `FIN` on drop, `RESET`, `STOP_SENDING`, `DATAGRAM`), фикс `server.rs`.
* **M3 (Стыковка, 0 правок в кодеке):** подмена `LocalLoopbackTransport` на `QuicTransport` и `WsMuxTransport`, подключение `VideoControl` (`RegisterTrack`/`UnregisterTrack` + pre-init flush), приоритет аудио в `GlobalNet`.
* *Критерий готовности:* `VoxyTile` стабильно идёт по localhost QUIC и WSS с симуляцией 5% потерь в `ChaosTransport` и сходится через RIR без `PLI`.

### Фаза 3: Параллельное развитие (независимые треки)

| Волна | Трек Видео (`lib_media` / `voxy_app`) | Трек Сети и Синхронизации (`lib_transport` / Server) |
| :--- | :--- | :--- |
| **Волна A** | **M4:** `H264Hw` (MF / VA-API / VT / WebCodecs + `openh264` fallback), GOP Uni-стримы (`VideoSync`), `AdaptiveController` (`VoxyTile <-> H264Hw`) | **T2b:** `WsMux` Production (`high`/`bulk` очереди, `WINDOW_UPDATE` мимо окна, `DATAGRAM_BATCH`, мгновенный flush для `StreamedResponse`, WASM `web_sys::WebSocket`, опциональный прокси) |
| **Волна B** | **M5:** `BitrateController` (AIMD), `QualityTier` (включая 2K/4K профили), `VideoReceiverReport`, SFU Simulcast (два серверных `Slot`), `AvSyncAnchor` | **T3:** `UdpAeadTransport` (`ChaCha20-Poly1305`, coalescing, anti-replay + NAT rebinding, Token Bucket Pacer, асинхронный DPLPMTUD) |
| **Волна C** | **M6:** `Passthrough` (Watch Together: `FileDemux` поверх `RangeReader` / `MediaRange`, DTS/PTS пейсер через `VideoSync`) | **T4:** `AdaptiveTransport` (`StateHandle` из `lib_utils`, `LogicalSession` с `FxHashMap`, `Detached`, `SessionResume`, `HealthMonitor`) + серверный **`SyncEngine`** |
| **Волна D** | **Оптимизации:** SIMD-ядра (`AVX2`/`NEON`/`simd128` с контролируемым `unsafe`), многопоточное распараллеливание 2K/4K (`rayon` / worker-pool по бенчмаркам), PBO для OpenGL 3.3, Adaptive Tile Budget | **T5:** Happy Eyeballs (QUIC + WSS + UDP-проба), кэш режима, переключатель `TransportMode` в UI `voxy_app` |

---

## 5. Сквозной контроль качества (CI)

* **Zero-Alloc Guard (`--features alloc-profiling`):** 1000 видеокадров, 10 000 вызовов `forward_raw` и 1000 пакетов `UdpAead` после прогрева → строго `0` аллокаций.
* **`unsafe` Audit & Miri:** все `unsafe`-блоки покрыты unit-тестами и проверяются через Miri (для скалярного кода) и fuzz-тесты.
* **Единый сьют на все бэкенды:** одни и те же интеграционные тесты (`VoxyTile` + `VideoSync` reset + `Audio Priority Stress` + `MediaRange` seek + `RegisterTrack` pre-init flush) проходят поверх `Quic`, `WsUdp` и `WsOnly` через `ChaosTransport`.
* **Миграция под нагрузкой:** обрыв QUIC посреди звонка с активным `H264Hw`, `VoxyTile` и `SyncEngine` → бесшовный переход на `WsUdp`/`WsOnly` без перерегистрации `Identity`, `VideoSync` сбрасывается и переоткрывается с IDR, оффлайн-батч `SyncEngine` применяется по `SyncOffset` без потери данных.