# Voxy Transport Layer Manifest (`lib_transport`, v1.9)

> **Статус:** Production / R&D Architecture Specification (v1.9 — синхронизировано с [`architecture.md`](./architecture.md))
>
> **Область:** `lib_transport` (`consts`, `quic`, `ws_mux`, `udp_aead`, `adaptive`, `datagram`, `telemetry`, `chaos`, `loopback`) → `lib_media` (Audio + Video), `SyncEngine` & SFU
>
> **Таргеты:** Native (`tokio` + `quinn`/`wtransport` + `wtx` + `UdpSocket`) + `wasm32-unknown-unknown` (`WebTransport` + `web_sys::WebSocket`)

_(Общие типы `Ssrc`, `Slot`, `Identity`, NewType-обёртки, 16-байтный бинарный `DatagramHeader`, `StreamErrorCode`, `RegisterTrack`/`UnregisterTrack`, `PreInitPolicy`, `SyncStreamHeader`, `MediaRangeRequest`, базовые трейты и дорожная карта вынесены в [`architecture.md`](./architecture.md).)_

## 1. Назначение и ключевые инварианты

`lib_transport` обеспечивает единый транспортный слой для чата, `SyncEngine`, `StreamedResponse`, прогрессивной загрузки файлов (`MediaRange`), сигналинга, многодорожечного аудио и гибридного видео с **автоматическим обходом блокировок QUIC и UDP (ТСПУ/DPI, корпоративные файрволы)** и **бесшовной миграцией протоколов посреди звонка**.

### Ключевые инварианты

1. **Разделение возможностей (`StreamTransport` vs `DatagramTransport`):** независимые трейты с `MaybeSend + MaybeSync` (для WASM).
2. **Единая семантика стримов:** `open_bi`, `open_uni`, `accept_bi`, `accept_uni`, `Prefix (kind + stream_id)`, `send.reset(StreamErrorCode)` и `recv.stop(StreamErrorCode)` работают одинаково в QUIC, `WsMux` и `LocalLoopbackTransport`.
3. **Разделение `LogicalSession` и `Carrier`:** логическая сессия (`Ssrc`, `FxHashMap` выданных `Identity`, битовые маски подписок, буфер control-сообщений) переживает обрыв и смену физического транспорта.
4. **Zero-Alloc, `const`-First, `consts.rs` и `FxHashMap`:** в `DatagramSender` используется slab-буфер (`consts::DATAGRAM_SLAB_MULTIPLIER`) и zero-copy `forward_raw`; все таймауты, пороги и лимиты вынесены в `consts.rs` (с комментариями) или `TransportConfig`; таблицы используют `FxHashMap` и битовые маски; `AdaptiveTransport` работает поверх **`StateHandle` из `lib_utils`**.
5. **Жёсткий приоритет управления и аудио:** `Control`, `Sync`, `StreamedResponse`, `Voice`, `Ephemeral` всегда уходят раньше `VoxyTile`, `VideoGop` и `MediaRange`.
6. **Изоляция медленного читателя:** зависший `WsRecv` одного стрима сбрасывается через `RESET(StreamErrorCode::FLOW_CONTROL_ERROR)` и не блокирует движок.
7. **Серверный контроль `Identity` и анти-флуд:** идемпотентный `RegisterTrackRequest`, явный `UnregisterTrackRequest`; незарегистрированный трафик молча дропается (0 байт в ответ).
8. **Без VPN-обфускации:** только стандартные протоколы (QUIC, TLS 1.3 + WebSocket:443, опциональные системные HTTP CONNECT / SOCKS5 прокси).

## 2. Матрица режимов и Happy Eyeballs (`TransportMode`)

Клиент поддерживает `TransportMode`: **`Auto` (по умолчанию)**, `Quic`, `WsUdp`, `WsOnly`.

| Режим        | `S: StreamTransport`           | `D: DatagramTransport`                           | Платформы                            | Когда используется                                      |
| :----------- | :----------------------------- | :----------------------------------------------- | :----------------------------------- | :------------------------------------------------------ |
| **`Quic`**   | `QuicTransport`                | `QuicTransport` (`.clone()`)                     | Native + WASM (`WebTransport`)       | По умолчанию (лучший путь, нет HoL)                     |
| **`WsUdp`**  | `WsMuxTransport` (TLS/TCP:443) | `UdpAeadTransport` (UDP + AEAD)                  | **Только Native**                    | QUIC заблокирован / троттлится DPI                      |
| **`WsOnly`** | `WsMuxTransport` (TLS/TCP:443) | `WsDatagramHandle` (`DATAGRAM`/`DATAGRAM_BATCH`) | Native + WASM (`web_sys::WebSocket`) | Заблокированы QUIC и UDP; либо браузер без WebTransport |

### Спекулятивный старт (Happy Eyeballs) в `TransportMode::Auto`

1. В `t = 0` запускается **QUIC** (согласуются `ProtocolVersion` и `CapabilityFlags`).
2. Если за `config.happy_eyeballs_quic_delay` (дефолт в `consts.rs`: `Millis(300)`) QUIC не установил соединение — параллельно стартует **WSS (`TCP:443`)**.
3. **UDP-проба (только Native):** поверх WSS сервер выдаёт `UdpSessionTicket { udp_session_id: UdpSessionId, session_key, udp_addr }`; клиент шлёт серию UDP-пингов (`consts::UDP_PROBE_ATTEMPTS`, таймаут `consts::UDP_PROBE_TIMEOUT`). Получен `Pong` → `WsUdp`, иначе → `WsOnly`.
4. **Кэширование на сессию:** выбранный режим запоминается до смены сети/рестарта.

## 3. Мультиплексор стримов поверх WSS (`WsMuxTransport`)

Runtime-агностичный модуль **`ws_mux`** с двумя тонкими адаптерами: **Native** (`wtx` + `crossfire`) и **WASM** (`web_sys::WebSocket`).

### 3.1. Проводной формат фрейма (5 байт)

```text
┌────────────────┬────────────────────┬─────────────────────────────┐
│ frame_type: u8 │ mux_id: MuxId LE   │ payload (0..WS_CHUNK_SIZE)  │
└────────────────┴────────────────────┴─────────────────────────────┘
```

- Коды: `0x01 OPEN_BI`, `0x02 OPEN_UNI`, `0x03 DATA`, `0x04 FIN`, `0x05 RESET(StreamErrorCode)`, `0x06 STOP_SENDING(StreamErrorCode)`, `0x07 DATAGRAM`, `0x08 WINDOW_UPDATE(u32 LE)`, `0x09 DATAGRAM_BATCH`.
- **Выдача `MuxId`:** `const IS_CLIENT: bool` — клиент нечётные `1, 3, 5...`, сервер чётные `2, 4, 6...` через `AtomicU32::fetch_add(2, Relaxed)`.
- **Константы в `consts.rs`:** `WS_CHUNK_SIZE` (4–8 КБ), `MAX_CONCURRENT_STREAMS` (64), `WS_INITIAL_WINDOW` (256 КБ), `WS_WINDOW_UPDATE_THRESHOLD` (64 КБ).
- **Мгновенный flush для `StreamedResponse`:** мелкие чанки уходят немедленно без ожидания заполнения `WS_CHUNK_SIZE`.

### 3.2. Приоритезация, `FxHashMap` и защита от дедлоков в `run_ws`

- **Две исходящие очереди:** `high_tx/rx` (`OPEN_*`, `RESET`, `STOP_SENDING`, `WINDOW_UPDATE`, `Voice`/`Ephemeral`, `Control`, `Sync`, `StreamedResponse`) и `bulk_tx/rx` (`VideoGop`, `MediaRange`, `VoxyTile`). На каждой итерации `run_ws` сначала дренирует `high_rx`, затем отправляет 1 чанк из `bulk_rx`.
- **Персональные каналы:** `streams: FxHashMap<MuxId, StreamInTx>` (bounded, `consts::WS_STREAM_CHANNEL_CAP`).
- **`WINDOW_UPDATE` всегда идёт через `high_tx` мимо лимита окна.** При переполнении `StreamInTx` движок не блокируется, а шлёт `RESET(StreamErrorCode::FLOW_CONTROL_ERROR)`.

### 3.3. Обязательные исправления текущей заготовки `ws/`

1. `WsSend::reset(code)` шлёт `WsMsg::Reset { mux_id, code }`, а не `WsMsg::Close`.
2. Авто-`FIN` при `Drop` у `WsSend`.
3. В `server.rs` вызывать `control.close(0, "").await` сразу после завершения `handler` до `tokio::join!`.
4. Опциональный системный прокси (`#[cfg(all(feature = "proxy", not(target_arch = "wasm32")))]`): `HTTP CONNECT` + `SOCKS5` до TLS-хендшейка.

## 4. Зашифрованные UDP-датаграммы (`UdpAeadTransport`)

```text
┌─────────────────────────────┬──────────────────┬───────────────────────────┬────────────┐
│ [coalesced:1 | udp_sid:31]  │ PacketNum (u64)  │ AEAD Ciphertext           │ Tag: 16 B  │
│ (4 B LE, AAD)               │ (8 B LE, Nonce+  │ (Single или Batch)        │            │
│                             │  AAD)            │                           │            │
└─────────────────────────────┴──────────────────┴───────────────────────────┴────────────┘
```

- **Шифрование:** `ChaCha20-Poly1305` (`lib_crypto`), оверхед ровно `consts::UDP_AEAD_OVERHEAD` (28 байт) поверх 16-байтного `DatagramHeader`.
- **Anti-Replay и NAT Rebinding:** `max_pkt_num: PacketNum`, битовая маска `replay_window: u64` и `peer_addr` хранятся в `UdpSessionEntry` (`FxHashMap<UdpSessionId, UdpSessionEntry>`). `peer_addr` обновляется только после валидного AEAD-тега.
- **Coalescing (Склейка):** pacer-таск добирает соседние датаграммы (`Voice` или мелкие `VoxyTile`) через `try_recv()` до `max_datagram_size()`, упаковывая их в `COALESCED` батч; приёмник нарезает их zero-copy через `Bytes::slice`.
- **Token Bucket Pacer (`u32`) и асинхронный DPLPMTUD:** видео ограничивается по `BitrateKbps`, аудио (`Voice`) идёт вне лимита. Старт с `consts::DEFAULT_MAX_DATAGRAM_SIZE` (`MaxDatagramSize(1050)`), фоновые пробы вверх/вниз (`consts::DPLPMTUD_PROBE_HIGH` / `LOW`) атомарно обновляют `AtomicU16`.
- **Pure-WSS Fallback (`WsDatagramHandle`):** `DATAGRAM_BATCH` в `WsMux`; при переполнении очереди датаграмма молча дропается (защита от TCP HoL).

## 5. Бесшовная миграция (`AdaptiveTransport`)

- **Клиент:** активный носитель в **`StateHandle<ActiveCarrier>` из `lib_utils`** (`enum { Quic, WsUdp, WsOnly }`) — lock-free чтение в hot path, `MaybeSend + MaybeSync` и немедленное пробуждение `receive_datagram_inner` без `arc-swap` и отдельного `watch`.
- **Сервер:** `SessionRegistry` (`FxHashMap<SessionId, LogicalSession>`) хранит `Ssrc`, `FxHashMap<NonceIdentity, Identity>`, белый список активных `Identity`, битовые маски подписок, `ResumeSecret`, `MigrationEpoch`, `UdpSessionId`. При обрыве — состояние `Detached` на `config.detached_session_ttl` (дефолт в `consts.rs`: `15–30 с`).
- **Рукопожатие миграции:**

```rust
pub struct SessionResumeRequest {
    pub session_id: SessionId,
    pub migration_epoch: MigrationEpoch,
    pub last_recv_ctrl_seq: CtrlSeq,
    pub auth_tag: AuthTag, // BLAKE3 keyed-hash по ResumeSecret
}

pub enum SessionResumeResponse {
    Accepted {
        last_recv_ctrl_seq: CtrlSeq,
        next_resume_secret: ResumeSecret, // ротация внутри TLS
    },
    Rejected(ResumeRejectReason), // InvalidAuth | StaleEpoch | SessionExpired | BufferOverflow
}
```

- **`HealthMonitor`:** все пороги (таймауты downgrade, порог `Permille`, интервалы Make-Before-Break, экспоненциальный backoff) задаются в `TransportConfig` с дефолтами из `consts.rs`. Апгрейд откладывается после резкого downgrade ABR.

## 6. Доработки `DatagramSender`, харденинг и тесты

- **Zero-copy `forward_raw`** + slab-буфер (`MAX_DATAGRAM_SIZE * consts::DATAGRAM_SLAB_MULTIPLIER`).
- **Харденинг сервера:** один общий `UdpSocket` на `UdpAeadServer`; молчаливый drop (0 байт в ответ) для неизвестного `UdpSessionId`, битого AEAD-тега и незарегистрированного `Identity`; per-IP rate-limit и лимиты в `TransportConfig`.
- **Тестирование:** `LocalLoopbackTransport`, `ChaosTransport`, unit- и негативные тесты (`WsMux`, `UdpAead`, миграция, `RegisterTrack`/`UnregisterTrack`, `SyncEngine` батчинг, `MediaRange` seek), Zero-Alloc Guard (0 аллокаций в `forward_raw` и `UdpAead`).

### Criterion-бенчмарки (`benches/transport_bench.rs`)

| Бенчмарк                                | Сценарий                                                        | Целевое время |
| :-------------------------------------- | :-------------------------------------------------------------- | :------------ |
| `datagram/prepare_packet_slab`          | Сборка 1100 Б датаграммы в slab-буфере `DatagramSender`         | **< 120 ns**  |
| `datagram/forward_raw`                  | Zero-copy ретрансляция `ReceivedDatagram` на SFU                | **< 60 ns**   |
| `switchable_datagram/hot_path_overhead` | `StateHandle` + `enum`-диспетчеризация на отправку              | **< 10 ns**   |
| `udp_aead/seal_1100b` / `open_1100b`    | `ChaCha20-Poly1305` упаковка / anti-replay + расшифровка 1100 Б | **< 1.2 µs**  |
| `udp_aead/coalesce_3_audio_slots`       | Склейка и упаковка 3 аудиослотов (3 × 96 Б) в 1 UDP-пакет       | **< 0.9 µs**  |
| `wsmux/frame_mux_demux_4kb`             | Кодирование и маршрутизация 4 КБ чанка в `WsMux`                | **< 400 ns**  |

## 7. План реализации

Поэтапная дорожная карта (`T1`–`T5`) находится в едином манифесте: [`architecture.md`](./architecture.md#4-поэтапная-дорожная-карта-zero-refactor-plan).
