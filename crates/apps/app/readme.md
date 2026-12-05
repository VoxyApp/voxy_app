# Voxy Client (`crates/apps/app`)

Кроссплатформенный клиент коммуникационной платформы **Voxy** на чистом Rust (`egui` / `eframe` + `voxy_dock`), поддерживающий нативный запуск на Desktop и сборку в WebAssembly (`wasm32-unknown-unknown` через `Trunk`).

**Статус:** вертикальный срез + активный рефакторинг. Не production. Данные — mock. Сеть→шина→UI не замкнута. Голос — UI готов, аудиопоток не замкнут. WASM — паритета нет.

---

## Что это (по истории коммитов, не по домыслам)

| Дата   | Коммит     | Что                                                                                                                             |
| ------ | ---------- | ------------------------------------------------------------------------------------------------------------------------------- |
| 28 ноя | `5a0ca84b` | **Приложения не существовало.** Real app shell — auth flow, DataManager, screen navigation.                                     |
| 28 ноя | `c801d947` | Докинг: egui_dock-style split layout, drag-and-drop, rendering fixes. **Концепт докинга доказан за 2 дня.**                     |
| 03 дек | `4d731d09` | **Начало полного рефакторинга.** Извлечение `voxy_dock` в отдельный крейт, event-driven модель, alloc-profiling за фиче-флагом. |
| 01 дек | `a170ec4a` | Phase 4: `pub` → `pub(crate)` во всех компонентах, удаление неиспользуемых deps.                                                |
| 01 дек | `9cd4f60a` | Phase 3: декомпозиция монолитов (popups, ui_kit/basic, screen_share/models).                                                    |
| 01 дек | `ae059881` | Phase 2: дедупликация DataManager ↔ MessageViewStore (10 методов → thin delegates).                                             |
| 01 дек | `087fd26a` | Phase 1: разрыв цикла data ↔ components (TransferState → data/types.rs).                                                        |
| 01 дек | `d8d2cdd8` | Извлечение app-логики из dock-модуля в app/ (VoxyApp, AppState, DockRenderer).                                                  |
| 01 дек | `ce994fe9` | `pub` → `pub(crate)` в компонентах, удаление Dock2 алиасов.                                                                     |
| 02 дек | `96f54903` | Headless alloc benchmark + demo mode. 6.0 allocs/frame, 48 B/frame baseline.                                                    |
| 03 дек | `f32d05ee` | PlayerUiState, SLOT_DOCK в колонках, allocator setup в lib.rs.                                                                  |
| 04 дек | `34ecc761` | egui/eframe в workspace root, DND UX, layout serialization, workspace deps.                                                     |
| 04 дек | `889aaf83` | Удаление `revisioned` из lib_sqlx, перенос в app storage.                                                                       |
| 04 дек | `e721dbfc` | Typed fixed-size records, SQLx message repository.                                                                              |
| 04 дек | `7668b658` | Scope-bound repository capabilities.                                                                                            |
| 04 дек | `3a7530fe` | Unify message ownership, SQLx executors.                                                                                        |
| 04 дек | `a04e4af7` | Harden media lifecycle, shared message delivery.                                                                                |
| 04 дек | `ccdbec0b` | **Последняя чистая точка.** Persistent message history, platform startup, L1/L2/L3.                                             |
| 04 дек | `973936b4` | Binary persistence, nonblocking bus fanout.                                                                                     |
| 04 дек | `70e26659` | Unify durable storage behind Rust backends (SQLite + IndexedDB).                                                                |
| 05 дек | `3356bb5b` | **HEAD.** Separate shared model types from networking.                                                                          |
| 05 дек | `8943831d` | **Параллельная ветка (кодек).** Не слита. Proc-macro, criterion 1.20x, byte-equality.                                           |

**Не «три пересборки». Один рефакторинг (архитектура) + один параллельный трек (кодек).**

---

## Ключевые особенности

### 1. Гибкий докинг (`voxy_dock`)

- Свободное разделение рабочего пространства по горизонтали и вертикали.
- Перетаскивание вкладок (drag-and-drop) с предпросмотром зон пристыковки.
- Вкладки: чаты, серверы, голосовой вызов, медиа-плеер, гайдлайн.
- Компактный мини-виджет звонка поверх док-панелей.
- **Извлечён в отдельный крейт 3 декабря** (`4d731d09`). Event-driven модель (DockEvent, pending_dock_events, Outbox). До этого — RefCell-callback'и внутри app.

### 2. Чаты и серверы

- Личные и групповые чаты с фильтрами («Все», «Личные», «Работа»).
- Серверы с текстовыми и голосовыми каналами.
- Реакции на сообщения (`ReactionKind`), файловые вложения с предпросмотром (изображения, видео, документы).
- Статусы набора текста (typing indicators), непрочитанные счётчики, бейджи.
- Delivery-состояния сообщений (отправлено / доставлено / прочитано) с retry.
- **L1:** `MessageViewStore` — владелец записей, видов, истории, ревизий. 10 панелей разделяют `Arc` payload, но имеют pane-local scroll, draft, selection, width, geometry.
- **L2:** native client cache — SQLx/SQLite worker, bounded Crossfire queues, scope, transactions, checked queries, keyset-before paging, lifecycle acks, client-only reset.
- **L3:** `message_server/` — fake server, 75ms latency, 60-message window, commits before reply, opaque UUIDs + independent sequence.

### 3. Голосовые каналы

- Отдельный экран активного звонка с карточками участников.
- Индикатор говорящего (voice activity).
- Управление микрофоном / камерой / демонстрацией экрана (Linux).
- Компактный мини-виджет звонка в боковой панели (call banner).
- Шумоподавление, stereo/hifi, выбор устройства ввода — в настройках.
- **Не закончено:** аудиопоток не замкнут. `lib_media` (аудиозахват, `vibraudio`, MMCSS) не подключен к `MediaController` в продакшен-пути. `worklet.js` лежит в корне — не подключен.

### 4. Медиа-плеер

- Встроенный плеер (`PlayerUiState`) с автопрогрессом при `playing`.
- Открывается через `Ctrl+P` или меню «Файл → Медиа-плеер».
- Тикер на кадре (`tick(dt)`) — не поллинг.
- Извлечён из `docked.rs` в `voxy_ui/components/player.rs` (3 дек).

### 5. Командная палитра (`Ctrl+K`)

- Быстрая навигация и вызов действий с клавиатуры.
- Поиск по чатам, каналам, командам.

### 6. Темы и дизайн-токены

- Настраиваемая тёмная палитра (токены в `design/design-tokens.tokens.json`).
- Пресеты: `Espresso` (по умолчанию), и все варианты из `ThemePreset::ALL`.
- Переключение темы в рантайме через меню «Тема» — мгновенное применение через `StateHandle`.

### 7. Аутентификация

- Экраны: Вход, Регистрация, 2FA / TOTP, Загрузка.
- `AuthStore` — изолированное хранилище состояния входа.
- Выход из аккаунта с корректным отключением медиа (`disconnect_media`).

### 8. Уведомления

- Экран уведомлений с бейджем непрочитанных в топбаре.
- `NotificationItem` — модель, `unread_notifications_count()`.

### 9. Профиль и поиск

- Экран профиля пользователя (`Profile`).
- Поиск с контекстом (`SearchContext`, `search_drawer_open`).
- `Ctrl+K` — палитра, `Ctrl+,` — настройки, `Ctrl+P` — плеер.

### 10. Камера и демонстрация экрана (Desktop / Linux)

- `CameraUiState` — захват камеры, отображение в отдельном экране.
- `ScreenUiState` (только Linux) — захват экрана, picker, интеграция с `MediaController`.
- Отключение при logout / конце звонка.
- Windows: Screen — `#[cfg(not(windows))]` (stub).

### 11. Гайдлайн (UI Kit)

- Встроенный экран гайдлайна (`UiKitState`, `GuidelinePage::ALL`).
- Переключение страниц из топбара.
- Overlay-режим «на весь экран».
- 4 страницы: basic controls, avatars/IDE/diff editor, addons/settings/accordions, media/telemetry/uploads.

### 12. WASM / Web

- Сборка через `Trunk` (`trunk serve`).
- `web.rs` — Web-адаптер рантайма сообщений (IndexedDB через `web-sys`).
- `tokio_with_wasm` — async-совместимость.
- `wasm-bindgen-test` — тесты в браузере (8 IndexedDB тестов прошли в Chrome).
- Заголовки `Cross-Origin-Opener-Policy` / `Cross-Origin-Embedder-Policy` для `SharedArrayBuffer`.
- **Не паритет:** `Camera`/`Screen` — `#[cfg(not(target_arch = "wasm32"))]`. `IndexedDB` — не кеш сообщений (заглушка). `WebTransport` — нет.

### 13. Профилирование аллокаций

- `CountingAllocator` (global) в debug и при `--features alloc-profiling`.
- `BenchAllocState` + `dock_scenarios` бенчмарк (8 сценариев × 20 кадров, 5 прогонов).
- `alloc_hud` — оверлей в UI (виджет в `draw_bench_overlay`).
- Baseline (Chats tab, 60 frames): 6.0 allocs/frame, 48 B/frame. 0 allocs на `SharedStr::Static`/`Shared` clone.
- `cargo bench -p app --bench dock_scenarios --features alloc-profiling`.

---

## Архитектура (кратко)

Детальная спецификация — в [`manifest.md`](manifest.md). Точка отсчёта рефакторинга — [`.refactor/prompt.md`](.refactor/prompt.md). Canonical snapshot — [`.refactor/current/README.md`](.refactor/current/README.md).

### Изоляция потоков

| Поток         | Технология                                 | Роль                                                     |
| ------------- | ------------------------------------------ | -------------------------------------------------------- |
| UI            | `egui` / `eframe`                          | Рендер на частоте монитора, без блокировок               |
| Шина событий  | `lib_bus` + `crossfire::select::Multiplex` | Приоритет команд (256) > данных (1), 0% CPU в простое    |
| Акторы данных | `HandlerSync` (std::thread)                | Батчат обновления, `request_repaint()` один раз на пачку |
| Сеть          | `lib_transport` (tokio)                    | Отдельный рантайм, `recv().await` без поллинга           |
| Аудио         | `lib_media` + `vibraudio`                  | Lock-free ring-буферы, Realtime MMCSS                    |

### Copy-on-Write `StateHandle`

`Arc::make_mut` + `tokio::sync::watch` — безопасная мутация глобальной конфигурации без UB и сырых указателей.

### `DataManager` → узкие сторожевые хранилища (в процессе)

**Не закончено.** Выделены: `AuthStore`, `CallStore`, `ChatStore`, `ServerStore`, `UiStore`, `MessageViewStore`. Фасад `DataManager` (40740 строк в `mod.rs`, 24871 строка тестов) оставлен для обратной совместимости. 5 `&mut`-геттеров (`chats()`, `call()`, `server()`, `ui()`, `auth()`) живы — **28 `pub` полей торчат наружу**. deslop: `field-leak` на каждом.

**Главный риск:** миграция не закончена. Старый интерфейс жив, новые сторожа не enforced. Любой новый код (включая кодек-миграцию) будет использовать `data.chats().chats[i]` напрямую — потому что геттер существует.

### `voxy_ui` module-cycle (не разорван)

```
screens/chat_screen/columns.rs ↔ app/mod.rs
```

`columns.rs` (17) → `SLOT_DOCK`, `AppEnvState` из `app`. `app/mod.rs` (46) → 37 типов из `screens`. **Жёсткая циклическая зависимость.** `VoxyApp` и `ChatsScreenState` знают друг о друге напрямую. Разделить без разрыва 37 связей нельзя.

### Структура `src/`

```
src/
├── voxy_ui/           # egui-интерфейс (117 файлов)
│   ├── app/           # VoxyApp, AppState, DockRenderer, registry, bench
│   ├── screens/       # auth, chat, voice, profile, search, notifications, camera, screen, ui_kit
│   ├── components/    # кнопки, иконки, бейджи, плеер, слайдеры, панели, media_telemetry, screen_share, video
│   ├── data/          # types.rs (все enum'ы), mock.rs (1556 строк — единственный источник данных), message_view.rs
│   ├── data_manager/  # DataManager (40К) + store/ (6 узких сторожей, миграция не закончена)
│   ├── theme/         # Palette, ThemePreset, VoxyTheme
│   └── messages.rs    # MessageWindow, WINDOW_SIZE, WindowView (37К)
├── message_runtime/   # нативный (tokio, 11К) + web.rs (wasm32, 12К) — два контура, не замкнутых
├── message_server/    # L3 fake server (cache, domain, generator, indexed_db, ingress, native, storage, web)
├── media/             # MediaController (35К), audio, camera, connection, screen
├── storage/           # SQLite (lib_sqlx), repository.rs (36К), только native
├── startup/           # native.rs, web.rs — конфигурация, пути, режимы
├── config.rs / error.rs
└── lib.rs / main.rs
```

---

## Что уже сделано (состояние на 5 декабря 2026)

### Ядро интерфейса

- [x] `VoxyApp` — корневое состояние, `eframe::App` (logic/ui/on_exit).
- [x] `AppState` — все UI-субсостояния (chats, voice, camera, screen, player, prefs, cmd_palette, ui_kit).
- [x] `DockRenderer` — интеграция `voxy_dock`, `collect_chat_events` (роутинг действий из дока в навигацию).
- [x] `registry.rs` — `ComponentRegistry` с `AppEnvState`, регистрация вкладок (COMP_CHATS, COMP_VOICE, ...).
- [x] Drag-and-drop вкладок (нативный `egui::DragAndDrop` + `voxy_dock::apply(DockOp::Close/MoveTo)`).
- [x] `voxy_dock` — отдельный крейт, event-driven, headless-тесты (`egui_dnd_tests.rs`), 8 сценариев.

### Чаты и сообщения

- [x] `ChatStore` — список чатов, selected_chat_id, фильтры (All/Personal/Work).
- [x] `ChatMessageItem`, `MessageAttachment`, `ReactionKind` — модели.
- [x] `MessageView` / `ViewFrame` / `ViewReport` — пагинация, окно `WINDOW_SIZE`.
- [x] Delivery-состояния (`DeliveryState`), retry одиночного сообщения и истории.
- [x] Typing indicators, unread counts, бейджи (`voxy_unread_badge`).
- [x] `MessageWindow` — кольцевой буфер сообщений для UI.
- [x] L2: SQLite worker, bounded Crossfire, scope, transactions, checked queries, keyset paging.
- [x] L3: fake server, 75ms, 60-msg window, commits before reply, opaque UUIDs.

### Голос и медиа

- [x] `VoiceUiState` — состояние звонка, `selected_channel`, адрес сервера.
- [x] `CallStore` — active, mic_muted, overlay_over_chat, close_voice_tab_requested.
- [x] `MediaController` — spawn, poll, disconnect_audio/camera/screen.
- [x] `voxy_call_banner` — компактный баннер LIVE с toggle mic/camera/screen/disconnect.
- [x] `PlayerUiState` + `tick(dt)` — автопрогресс, `open_media_player` / `Ctrl+P`.
- [x] Camera (Desktop) и Screen (Linux) — `request_camera_connect` / `request_screen_connect`.
- [ ] **Аудиопоток не замкнут.** `lib_media` не подключен к `MediaController`. `worklet.js` не подключен.

### Навигация и экраны

- [x] `AppScreen` — 15+ вариантов (Login, TwoFactor, Register, Loading, Chats, ChatThread(u64), Search, Notifications, Profile, GroupProfile(u64), Servers, Voice, Camera, Screen, UiKit).
- [x] `ScreenNavAction` — OpenScreen, OpenChat, OpenGroupProfile, StartCall, StartServerCall, OpenPreferences, CloseScreen, OpenMediaPlayer.
- [x] `open_singleton_screen`, `open_chat_thread`, `open_voice_split`, `process_pending_nav`.
- [x] Топбар: меню «Файл» (Настройки, Выйти), «Тема» (все пресеты), «Команды (Ctrl+K)», «Гайдлайн», колокольчик уведомлений.

### Аутентификация

- [x] Экраны: Login, Register, TwoFactor, Loading — `show_*_screen` в `screens/mod.rs`.
- [x] `AuthStore` — logged_in, изоляция от остальных данных.
- [x] `logout()` — disconnect_media + сброс auth_screen + data.logout().

### Хранение (native only)

- [x] `storage/` — SQLite через `lib_sqlx` + `sqlx 0.9`.
- [x] `CacheScope` (tenant/account — 16 байт каждый), `ScopeKey` (32 байта).
- [x] `MAX_BATCH_MESSAGES=256`, `MAX_PAYLOAD_BYTES=256KB`, `MAX_BATCH_BYTES=4MB`.
- [x] `MessageCache` — L2-кеш, opaque versioned payloads, sequence от сервера.
- [x] Durable sending: `pending_messages`, `message_nonces` migrations, stable nonce, server-side dedup, optimistic L1, pending/error/retry UI.
- [x] Browser: IndexedDB v2, pending recovery, nonce dedup, atomic promotion. 8 тестов в Chrome.

### WASM

- [x] `message_runtime/web.rs` — Web-адаптер (IndexedDB через `web-sys`).
- [x] `tokio_with_wasm` — async-совместимость.
- [x] `Trunk.toml` — COOP/COEP заголовки, TLS-сертификаты.
- [x] `wasm-bindgen-test` — 8 браузерных тестов.
- [ ] **Паритета нет.** `Camera`/`Screen` — `#[cfg(not(wasm32))]`. `IndexedDB` — не кеш. `WebTransport` — нет.

### Профилирование

- [x] `CountingAllocator` (global) — debug + `alloc-profiling`.
- [x] `BenchAllocState` — сценарии докинга, `--demo-screens` / `VOXY_DEMO_SCREENS`.
- [x] `alloc_hud` — оверлей в UI.
- [x] Baseline: 6.0 allocs/frame, 48 B/frame. 0 allocs на `SharedStr` clone.
- [x] `cargo bench -p app --bench dock_scenarios --features alloc-profiling`.

### Тесты

- [x] `config_tests.rs` — конфигурация.
- [x] `headless_alloc_test.rs` — аллокации в headless (60 frames, 8 сценариев × 20 кадров).
- [x] `message_runtime/tests.rs` — рантайм (28К строк).
- [x] `storage/tests.rs` — SQLite (11К строк).
- [x] `lib_bus` — 10 тестов.
- [x] WASM — 8 IndexedDB тестов в Chrome.
- [ ] **2 failed** (известно почему, см. блокеры выше).

---

## Планы развития

**Источник:** [`.refactor/current/REFACTOR_PLAN.md`](.refactor/current/REFACTOR_PLAN.md). Не «дорожная карта» — ordered remaining work.

### P0 — recorded passing validation and final repeat

- [ ] Full native cargo build/check/all-targets, app tests, full WASM check/build, Trunk packaging, native SQLite integrity/WM_CLOSE smoke, actual Chrome WebRunner/IndexedDB smoke.
- [ ] Native app deslop — zero with unchanged allowlist. WASM deslop — one measured shallow-components target, baseline unknown.
- [ ] Parent repeating checks/smoke after final direct-Promise-await change — **not claimed complete**.
- [ ] Strict app clippy — **blocked by unrelated dependency diagnostics**.

### P1 — contract hardening

- [ ] Portable typed errors and session/account epochs across async boundaries.
- [ ] Server contract: tenant + partition identity, stable ordering/revision/tombstone, opaque cursors. **Keep future Scylla bucket/partition in a separate server boundary.**
- [ ] Late/reversed/duplicate result, edit/delete, account switch, same-revision conflict tests.
- [ ] **Не делать:** не заявлять UUID chronology. Не `IndexMap` position → chronology.

### P2 — bounded memory and pane lifecycle

- [ ] Global queued/resident byte budget, bounded L1 resident set, eviction, explicit range pinning.
- [ ] **`Arc::strong_count` is not an eviction policy.**
- [ ] Register pane open/close independently from draw visibility; preserve hidden-pane anchor.
- [ ] Search normalization/clones, staged-file clones, geometry range sums, attachment COW — **only after matched workload measurements**.

### P3 — mutations and product services

- [ ] Server mutation/ack semantics → durable client outbox (operation IDs, retry, dedup, crash recovery).
- [ ] **Current send/edit/reactions are L1-only. Must not be described as delivered.**
- [ ] Real service/gateway runtime lifetime, activity/slot subscriptions, SFU hot-slot.
- [ ] **Do not implement these as a local fake in the app slice.**

### Кодек-миграция (параллельная ветка, не в основной)

- [ ] `lib_codec` → `lib_protocol` (proc-macro для Encode/Decode на каждую структуру).
- [ ] `codec_shadow` (17 тестов) + `old_codec_golden` (5 тестов) — byte-equality proof.
- [ ] Criterion: encode 25.7ns vs 89.9ns old (0.29x), decode 162.4ns vs 150.6ns (1.08x). Gate 1.20x.
- [ ] **Не слита в основную ветку.** Когда сольётся — `lib_protocol` станет зависимостью `app`, все `field-leak`'и `DataManager` станут видимы deslop'у.
- [ ] `codec_concept.md` — **concept only, not implemented.**

### UUID v7 (обязательное требование, не начато)

- [ ] `IdUuid::now_v7()` уже вызывает `Uuid::now_v7()`. `lib_utils::time::Timestamp` — нет.
- [ ] Wire/SQLx — 16-byte UUID representation сохранить.
- [ ] Проверить serde, SQLx, protocol, native и WASM call sites.
- [ ] **Не менять все ID механически без оценки миграции уже сохранённых данных.**
- [ ] Nonce операции должен оставаться стабильным при retry и не генерироваться заново.
- [ ] UUID v7 не заменяет server sequence/revision/cursor и не гарантирует глобальный серверный порядок при clock skew.

### Что не делается (explicit non-goals)

- No mechanical rename/re-export, second `MessageStore`, broad generic repository/event-bus framework.
- No all-history L1 load, UUID chronology, AudioWorklet persistence, SQLx-to-IndexedDB equivalence claim.
- No production Scylla buckets/sharding, tenant+partition server deployment, real remote server, durable outbox/mutation ack, CRDT/OT, activity service, new gateway.
- **Не добавлять в `.deslop-please.allow`.** Не менять `service_auth`/generic `lib_sqlx` без compile blocker.
- **Не называть server ack recipient delivery/read receipt.**

---

## Сборка, запуск и бенчмарки

### Desktop

```bash
cargo run -p app
```

### Web / WASM (`Trunk`)

Из директории `crates/apps/app`:

```bash
trunk serve
```

В `Trunk.toml` настроены заголовки `Cross-Origin-Opener-Policy: same-origin` и `Cross-Origin-Embedder-Policy: require-corp` (необходимы для `SharedArrayBuffer` и многопоточного WASM), а также TLS-сертификаты из `.certs/cert.pem` и `.certs/key.pem`.

### Тесты и бенчмарки

```bash
# Юнит-тесты клиента (включая проверку аллокаций в headless-режиме)
cargo test -p app

# Бенчмарк сценариев докинга с профилированием аллокаций
cargo bench -p app --bench dock_scenarios --features alloc-profiling
```

### deslop-please (структурный линтер)

```bash
deslop-please --lang rust --allow .deslop-please.allow
```

Файл `.deslop-please.allow` заморожен на Phase 0. Новые ошибки — чинить, не добавлять в allowlist. Текущий baseline: 3 diagnostics (module-cycle в `voxy_ui`, `lib_nats`, `voxy_dock`).

### Известные блокеры (2 failed теста)

```bash
# 1. storage::repository::rollback_tests::unsupported_schema_is_rejected_without_ddl
#    fixture вставляет version 2, migration занимает version 2.
#    Исправить: fixture на version 99 (1 строка). Не менять production migration semantics.

# 2. message_runtime::tests::complete_cache_does_not_call_offline_server
#    offline fake вызывает ошибку вместо возврата полного cache hit.
#    Определить policy: для явно полного cached latest page разрешить stale offline hit.
#    Не ломать dynamic latest discovery для sent messages с sequence > 1_000_000.
```

---

## Скриншоты

### Стартовый экран и список чатов

![Стартовый экран Voxy](design/actual/image%201.png)

### Групповой чат

![Групповой чат](design/actual/image%202.png)

### Разделение рабочей области и вложения

![Две панели и вложение](design/actual/image%203.png)

### Серверы и каналы

![Серверы и каналы](design/actual/image%204.png)

### Многоколоночная компоновка

![Трёхколоночная компоновка](design/actual/image%205.png)

### Смешанная сетка панелей

![Смешанная сетка док-панелей](design/actual/image%206.png)

### Перетаскивание вкладок (Drag-and-Drop)

![Перетаскивание вкладок](design/actual/image%207.png)

### Голосовой вызов

![Голосовой вызов](design/actual/image%208.png)

---

## Быстрый старт для разработчика

1. **Добавить экран/вкладку?** → вариант в `enum AppScreen` + рендер в `screens/` + `ScreenNavAction::OpenScreen`. Не трогать сеть и шину.
2. **Передать действие из UI в бэкенд?** → вариант в `AppEvent` + `self.pending_events.push(...)`.
3. **Новая коллекция данных?** → структура актора с `HandlerSync` + `watch::Sender<Arc<T>>` для UI. Не держать `&mut` в UI-потоке. **Не добавлять `&mut`-геттер в `DataManager` — миграция не закончена, фасад будет удалён.**
4. **Новая тема?** → `ThemePreset` вариант + токены в `design/design-tokens.tokens.json`.
5. **Новый кодек для структуры?** → `#[messagepack]` proc-macro в `lib_codec_macro`. Не писать руками Encode/Decode. Кодек-миграция — отдельная ветка, не слита.
6. **Перед коммитом:** `cargo test -p app --offline --locked` (92 passed, 2 known failures). Не коммитить sending-срез без проверки. Не добавлять в `.deslop-please.allow`.

---

## Точка отсчёта рефакторинга

**Читать в этом порядке:**

1. [`.refactor/prompt.md`](.refactor/prompt.md) — точка остановки, что делать, правила сессии.
2. [`.refactor/current/README.md`](.refactor/current/README.md) — canonical snapshot.
3. [`.refactor/current/REFACTOR_PLAN.md`](.refactor/current/REFACTOR_PLAN.md) — ordered remaining work.
4. [`.refactor/current/MESSAGE_STORAGE_PLAN.md`](.refactor/current/MESSAGE_STORAGE_PLAN.md) — L1/L2/L3 contract.
5. [`.refactor/current/RATIONALE.md`](.refactor/current/RATIONALE.md) — decisions, evidence, limitations.
6. [`.refactor/progress/SESSION-RESULT.md`](.refactor/progress/SESSION-RESULT.md) — latest implementation result.
7. [`.refactor/progress/VALIDATION.md`](.refactor/progress/VALIDATION.md) — validation matrix.

**Последняя чистая точка:** `ccdbec0b` (2026-12-04). После неё — незакоммиченный sending-срез. **Не откатывать без проверки, не коммитить автоматически.**
