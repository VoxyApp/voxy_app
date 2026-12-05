# Voxy

**Voxy** — экспериментальная высокопроизводительная коммуникационная платформа на чистом Rust (клиент для Desktop/Web + микросервисный бэкенд поверх QUIC, WebTransport и NATS).

Проект является частной разработкой. Лицензия в файле `LICENSE` относится к условиям распространения исходного кода как есть. **Использование кода в любых целях без прямого разрешения автора запрещено.**

---

## Текущее состояние (декабрь 2026)

Проект находится в **активном рефакторинге**. Не является production-ready.

| Слой                                                 | Статус                                  | Что                                                                                                        |
| ---------------------------------------------------- | --------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| **Клиент (`crates/apps/app`)**                       | Вертикальный срез + рефакторинг         | Докинг, чаты, голос (UI), аутентификация, WASM-сборка. Данные — mock. Сеть→шина→UI не замкнута.            |
| **Кодек (`crates/libs/lib_codec` → `lib_protocol`)** | Параллельная миграция (отдельная ветка) | Proc-macro для Encode/Decode, criterion-гейт 1.20x, byte-equality proof. Не слит в основную ветку.         |
| **Сервисы (`crates/services/`)**                     | Скелет                                  | `service_auth` (OAuth 2.1 + PKCE), `service_messages` (QUIC), `service_voice` (SFU-скелет). Не production. |
| **Хранение**                                         | L2/L3 вертикальный срез                 | SQLite (native) + IndexedDB (WASM), durable sending с nonce/dedup. 2 failed теста (известно почему).       |

**Последняя чистая точка:** `ccdbec0b` (2026-12-04). После неё — незакоммиченный sending-срез. Не откатывать без проверки.

**Известные блокеры:**

- `storage::repository::rollback_tests::unsupported_schema_is_rejected_without_ddl` — fixture вставляет version 2, migration занимает version 2. Исправить fixture на version 99.
- `message_runtime::tests::complete_cache_does_not_call_offline_server` — offline cache policy не определена.
- UUID v7 — обязательное требование, compatibility patch не написан.

---

## Архитектура проекта

Репозиторий организован как единый Cargo Workspace (`edition = "2024"`, Rust `nightly`) и разделён на три основных слоя:

```text
voxy_app/
├── crates/
│   ├── apps/app/              # Клиентское приложение (Desktop + Web/WASM)
│   ├── services/              # Микросервисы бэкенда (QUIC / HTTP / NATS)
│   └── libs/                  # Общие внутренние библиотеки и фреймворки
├── docker/                    # Локальная инфраструктура (Postgres, Valkey, NATS)
├── gen_certs                  # Скрипт генерации TLS-сертификатов для локальной разработки
├── test-libs.sh               # Скрипт прогона тестов по всем крейтам в crates/libs
└── cloc-all.sh                # Подсчёт метрик кода (cloc) по библиотекам и сервисам
```

### Рефакторинг (активный)

Полная пересборка архитектуры клиента начата 3 декабря 2026. Не «три пересборки» — **один непрерывный рефакторинг**:

- **Phase 1** (087fd26a): разрыв цикла `data` ↔ `components`. `TransferState` → `data/types.rs`.
- **Phase 2** (ae059881): дедупликация `DataManager` ↔ `MessageViewStore`. 10 методов → thin delegates.
- **Phase 3** (9cd4f60a): декомпозиция монолитов. `app/popups.rs`, `ui_kit/basic/`, `screen_share/models.rs`.
- **Phase 4** (a170ec4a): `pub` → `pub(crate)` во всех компонентах. Удаление неиспользуемых deps.
- **Извлечение крейта** (4d731d09): `voxy_dock` — отдельный крейт, event-driven модель, alloc-profiling за фиче-флагом.
- **Хранение** (e721dbfc, 7668b658, 3a7530fe): SQLx repository, scope-bound capabilities, typed fixed-size records.
- **Сообщения** (973936b4, 70e26659): binary persistence, nonblocking bus fanout, durable sending (SQLite + IndexedDB).

**Кодек-миграция** (параллельная ветка, 22 коммита за 5 декабря): `lib_codec` → `lib_protocol`, proc-macro генерирует `Encode`/`Decode` для структур, `codec_shadow` (17 тестов) + `old_codec_golden` (5 тестов), criterion 1.20x. **Не слита в основную ветку.** Когда сольётся — `lib_protocol` станет зависимостью `app`, и все `field-leak`'и `DataManager` станут видимы deslop'у.

**Не закончено:**

- `DataManager` — фасад жив (28 pub полей, 5 `&mut`-геттеров), миграция не завершена.
- `voxy_ui` module-cycle: `screens` ↔ `app` (37 связей). `columns.rs` импортирует `SLOT_DOCK`, `AppEnvState` из `app`.
- Сеть→шина→актор→UI не замкнута. `retry_message` / `retry_message_history` — локально в `DataManager`, не в шине.
- Голос — UI готов, аудиопоток не замкнут. `worklet.js` не подключен к `MediaController`.
- WASM — паритета нет. `Camera`/`Screen` — `#[cfg(not(target_arch = "wasm32"))]`. `IndexedDB` — заглушка.
- Данные — `mock.rs` (1556 строк). Нет серверного бэкенда.

---

## Клиентское приложение (`crates/apps/app`)

Кроссплатформенный клиент на базе `egui` / `eframe`, поддерживающий как нативный десктопный запуск, так и сборку в WebAssembly (`wasm32-unknown-unknown` через `Trunk` с поддержкой `COOP`/`COEP` и AudioWorklet).

Подробная документация клиента, описание модулей, планы развития и полная галерея экранов: **[`crates/apps/app/readme.md`](crates/apps/app/readme.md)**.

### Ключевые архитектурные принципы

- **Изоляция потоков:** Полное разделение UI-потока (`egui`), асинхронной шины событий (`lib_bus` на `crossfire::select::Multiplex` с приоритетами), акторов данных (`HandlerSync`), сетевого рантайма `tokio` (`lib_transport`) и аудиодвижка (`lib_media` + `vibraudio`). В UI-потоке запрещены блокировки и мьютексы.
- **Copy-on-Write состояние:** Использование `Arc::make_mut` (`StateHandle`) и реактивной доставки обновлений через `tokio::sync::watch` без блокировок на стороне UI.
- **Минимизация перерисовок:** Батчинг событий в акторах (один `request_repaint()` на пачку сообщений) и нулевое потребление CPU в режиме простоя.
- **Система панелей:** Кастомный тайловый докинг (`voxy_dock`) с поддержкой перетаскивания вкладок и гибкой компоновки рабочего пространства.

### Скриншоты интерфейса

_Групповой чат с реакциями (`image 2.png`):_

![Групповой чат](crates/apps/app/design/actual/image%202.png)

_Серверы, текстовые и голосовые каналы, split-view докинга (`image 4.png`):_

![Серверы и каналы](crates/apps/app/design/actual/image%204.png)

_Перетаскивание вкладок в `voxy_dock` с подсветкой зоны пристыковки (`image 7.png`):_

![Перетаскивание вкладок](crates/apps/app/design/actual/image%207.png)

_Активный голосовой вызов в канале и текстовые чаты рядом (`image 8.png`):_

![Голосовой вызов](crates/apps/app/design/actual/image%208.png)

Все 8 скриншотов с описаниями доступны в [`crates/apps/app/readme.md`](crates/apps/app/readme.md).

---

## Микросервисы (`crates/services/`)

Взаимодействие сервисов строится на разделении транспорт:

- **HTTP (`axum`)** — только публичный вход `service_auth` (OAuth-редиректы, формы, выдача токенов).
- **QUIC / WebTransport (`lib_transport`, `service_framework`)** — клиент-серверный и межсервисный RPC/стриминг, а также передача голоса по QUIC datagrams.
- **NATS JetStream (`lib_nats`)** — асинхронная шина событий и fan-out между сервисами.

Реализованные сервисы:

| Сервис             | Транспорт        | Назначение                                                  | Ключевые зависимости                                |
| ------------------ | ---------------- | ----------------------------------------------------------- | --------------------------------------------------- |
| `service_auth`     | HTTP + QUIC      | OAuth 2.1 + PKCE, сессии, Ed25519-токены, роли и `PermMask` | Axum, PostgreSQL, Valkey, `lib_token`, `lib_crypto` |
| `service_messages` | QUIC             | Чаты (DM/группы), сообщения, история, read state, реакции   | PostgreSQL, Scylla, Valkey, NATS                    |
| `service_voice`    | QUIC (datagrams) | Голосовой SFU-маршрутизатор с клиентским сведением          | `service_framework`, `lib_transport`                |

Целевая карта сервисов и этапы развития описаны в `crates/services/about.md` и `crates/services/stages.md`.

---

## Внутренние библиотеки (`crates/libs/`)

- **Сеть, транспорт и фреймворк:**
  - `service_framework` — рантайм для connection-oriented сервисов поверх QUIC (handshake, supervisor, control stream, orchestrator loop).
  - `lib_transport` — обёртки над QUIC / WebTransport (`webtrans`).
  - `lib_protocol` — типы протокола, `envelope`, команды, состояния и обработчики. **Миграция кодека — в отдельной ветке.**
  - `lib_nats` — клиент и абстракции для работы с NATS JetStream.
  - `lib_codec` (`lib_codec_core`, `lib_codec_macro`) — бинарный кодек и макросы сериализации. **Кодек-миграция → `lib_protocol`.**
- **Безопасность, БД и модели:**
  - `lib_crypto` — криптографические примитивы (Ed25519, AES-GCM, ChaCha20-Poly1305, BLAKE3).
  - `lib_token`, `lib_auth` — работа с токенами и контекстом аутентификации.
  - `lib_sqlx` (`lib_sqlx_core`, `lib_sqlx_macro`) — инфраструктура поверх `sqlx` (PostgreSQL / SQLite).
  - `lib_models` — общие доменные модели.
- **Клиент, UI и медиа:**
  - `voxy_dock` — кастомная библиотека док-панелей для `egui`. **Извлечена в отдельный крейт 3 декабря.**
  - `voxy_common` — общие компоненты клиента, профилирование аллокаций, строковые утилиты.
  - `lib_bus`, `lib_thread` — многопоточная шина событий на `crossfire` и управление потоками.
  - `lib_media`, `vibraudio`, `vibravidio` — подсистемы захвата, кодирования, микширования и воспроизведения аудио и видео.
- **Утилиты:** `lib_common`, `lib_utils`, `lib_macros`.

---

## Технологический стек

- **Язык:** Rust (`nightly`, `edition = "2024"`, нативные таргеты и `wasm32-unknown-unknown`)
- **UI:** `egui`, `eframe`, `voxy_dock`, `Trunk` (для Web/WASM)
- **Асинхронность и многопоточность:** `tokio`, `tokio_with_wasm`, `crossfire`
- **Сеть и брокер:** `webtrans` (QUIC/WebTransport), `axum` (HTTP для `service_auth`), `async-nats` (NATS JetStream)
- **Аудио/Видео:** `vibraudio`, `vibravidio`, `lib_media`
- **Хранилища:** `SQLx` (PostgreSQL 17, SQLite), Valkey, ScyllaDB

---

## Быстрый старт и разработка

### Требования

- Rust toolchain (`nightly`, компонент `rust-src`, таргет `wasm32-unknown-unknown` — см. `rust-toolchain.toml`)
- Docker и Docker Compose (для локальной БД, Valkey и NATS)
- `trunk` (опционально, для запуска клиента в браузере)
- `openssl` (опционально, для генерации локальных TLS-сертификатов)

### 1. Запуск инфраструктуры

```bash
docker compose -f docker/docker-compose.yml up -d
```

Поднимаются:

- **PostgreSQL 17** (`127.0.0.1:5434`, БД `app_db`)
- **Valkey** (`127.0.0.1:6379`)
- **NATS JetStream** (`4222` — клиенты, `8222` — мониторинг) и `nats-box`

### 2. Сборка и запуск

**Десктопный клиент:**

```bash
cargo run -p app
```

**Web/WASM-клиент (из `crates/apps/app`):**

```bash
trunk serve
```

> Для локального HTTPS/WebTransport в `crates/apps/app/Trunk.toml` ожидаются сертификаты в `.certs/cert.pem` и `.certs/key.pem` (шаблон генерации находится в скрипте `gen_certs`).

**Сервисы бэкенда:**

```bash
cargo run -p service_auth
cargo run -p service_messages
cargo run -p service_voice
```

### 3. Тестирование и проверка кода

```bash
# Прогон тестов всех библиотек в crates/libs с --all-features
./test-libs.sh

# Тесты всего workspace
cargo test --workspace

# Подсчёт строк кода по библиотекам и сервисам
./cloc-all.sh
```

**Deslop (структурный линтер):**

```bash
deslop-please --lang rust --allow .deslop-please.allow
```

Файл `.deslop-please.allow` заморожен на Phase 0. Новые ошибки — чинить, не добавлять в allowlist. Текущий baseline: 3 diagnostics (module-cycle в `voxy_ui`, `lib_nats`, `voxy_dock`).

---

## Документация

- [`crates/apps/app/readme.md`](crates/apps/app/readme.md) — документация клиентского приложения (возможности, скриншоты, структура модулей, сборка, планы развития).
- [`crates/apps/app/manifest.md`](crates/apps/app/manifest.md) — архитектурный манифест клиента (потоки, шина, акторы, контракты).
- [`crates/apps/app/.refactor/prompt.md`](crates/apps/app/.refactor/prompt.md) — точка отсчёта рефакторинга. Читать в первую очередь.
- [`crates/apps/app/.refactor/current/README.md`](crates/apps/app/.refactor/current/README.md) — canonical snapshot рефакторинга.
- [`crates/apps/app/.refactor/current/REFACTOR_PLAN.md`](crates/apps/app/.refactor/current/REFACTOR_PLAN.md) — ordered remaining work.
- [`crates/services/about.md`](crates/services/about.md) — описание и карта микросервисов.
- [`crates/services/vision.md`](crates/services/vision.md) — концепт-манифест и продуктовое видение платформы.
- [`crates/services/stages.md`](crates/services/stages.md) — дорожная карта и этапы развития сервисов.

---

## Разработчик

- **Автор:** `grapple228`
- **Статус:** Частная исследовательская разработка; не предназначена для публичного использования в текущем виде.
