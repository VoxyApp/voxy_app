# Services

Обзор микросервисов проекта. Каждый сервис — отдельный крейт в этой директории.



## Транспорт

- **HTTP** — только `service_auth`. Это публичный вход для браузера (OAuth-редиректы, формы, статика).
- **QUIC** — все остальные сервисы. Клиент подключается к `service_gateway` по QUIC, gateway проксирует команды в остальные сервисы по QUIC.
- **NATS** — асинхронные события и fan-out между сервисами.
- **HTTP внутри проекта не используется.** Ни для межсервисного общения, ни для клиентов (кроме auth).

## Карта

| Сервис              | Транспорт      | Назначение                                              | Ключевые зависимости       |
|---------------------|----------------|---------------------------------------------------------|----------------------------|
| `service_auth`      | HTTP + QUIC    | OAuth 2.1, сессии, токены, роли                         | Postgres, Valkey            |
| `service_users`     | QUIC           | Профили, друзья, блокировки, настройки                  | Postgres, Valkey            |
| `service_guilds`    | QUIC           | Сервера, каналы (метаданные), роли, права, приглашения  | Postgres, Scylla, Valkey    |
| `service_messages`  | QUIC           | Чаты (DM/группы), сообщения, read state, реакции        | Postgres, Valkey, NATS      |
| `service_gateway`   | QUIC           | Точка входа для клиентов, fan-out событий, подписки     | NATS, Auth                 |
| `service_files`     | QUIC           | Загрузка, хранение, раздача файлов, превью              | S3/MinIO, Postgres         |
| `service_presence`  | QUIC           | Online/offline/dnd, typing, активности                  | Valkey                      |
| `service_notify`    | QUIC           | Push, email, in-app уведомления                         | NATS, APNs/FCM/SMTP        |
| `service_search`    | QUIC           | Полнотекстовый поиск по сообщениям/юзерам/серверам      | Millisearch, NATS       |
| `service_voice`     | QUIC (datagrams) | SFU для голосовых каналов, forwarding аудио           | QUIC datagrams             |

---

## service_auth

Единственный сервис с HTTP-входом. Единая точка аутентификации и авторизации. OAuth 2.1 + PKCE.

**Делает:**
- HTTP-эндпоинты для браузера: `/authorize`, `/login`, `/authorize/continue`, `/authorize/confirm`, `/token`, `/me`, `/health`
- Регистрация, логин, логаут
- Выдача access/refresh/id/csrf/tmp токенов (Ed25519)
- Управление сессиями (создание, ротация, revoke, compromise detection)
- Хранение ролей и `PermMask` пользователя
- Tenant resolution по поддомену
- Выдача токенов по QUIC для внутренних сервисов (валидация, refresh)

**Не делает:**
- Профили (это `service_users`)
- Права на каналы/сервера (это `service_guilds`)

**Стек:** Axum (HTTP), `lib_transport` (внутренний), Postgres, Valkey, `lib_token`, `lib_crypto`.

---

## service_users

Данные пользователей, не связанные с аутентификацией.

**Делает:**
- Профили: `display_name`, `avatar`, `bio`, `custom_status`
- Друзья, заявки в друзья, блокировки
- Пользовательские настройки (уведомления, тема, приватность)
- Публичный поиск юзеров (делегирует в `service_search`)

**Не делает:**
- Credentials, пароли, токены (это `service_auth`)
- Online-статус (это `service_presence`)

**Стек:** QUIC (`lib_transport`), Postgres, Valkey.

---

## service_guilds

Сервера (гильдии), каналы и права. Источник истины по `PermMask` на уровне сервера и канала.

**Делает:**
- CRUD серверов, участников, ролей
- CRUD каналов (метаданные: имя, тип, position, category)
- Роли с `PermMask`, назначение ролей участникам
- Приглашения (коды, TTL, лимиты)
- Агрегация `PermMask` участника по его ролям
- Audit log действий
- Публикация событий `RoleUpdated`, `MemberUpdated`, `ChannelPermsUpdated` для инвалидации кэшей

**Не делает:**
- Хранение сообщений (это `service_messages`)
- Аутентификация (это `service_auth`)

**Стек:** QUIC (`lib_transport`), Postgres, Valkey, NATS.

---

## service_messages

Чаты (DM/группы) и сообщения в каналах. Самая горячая точка записи.

**Делает:**
- Отправка, редактирование, удаление сообщений
- История сообщений (cursor-пагинация)
- Read state (непрочитанные, `last_read_id`, счётчики упоминаний)
- Реакции
- Треды (если включены)
- Вложения — ссылки на `service_files` по `attachment_id`
- Sequence per channel (монотонный порядок)
- Публикация `MessageCreated/Edited/Deleted` в NATS
- Проверка прав через кэш `PermMask` из `service_guilds`

**Не делает:**
- Хранение файлов (это `service_files`)
- Хранение метаданных каналов (это `service_guilds`)
- Поиск (это `service_search`)

**Стек:** QUIC (`lib_transport`), Postgres, Scylla, Valkey, NATS.

---

## service_gateway

Единственная точка входа для клиентов по QUIC. Real-time слой. Держит постоянные соединения и рассылает события.

**Делает:**
- QUIC-соединения с клиентами (стримы Control/Chat/File/Notification/Presence/VoiceControl)
- Аутентификация клиента через access-токен от `service_auth`
- Управление подписками (какие каналы/сервера слушает клиент)
- Fan-out событий из NATS в стримы клиента
- Heartbeat, keep-alive
- Маршрутизация команд от клиента в NATS (`core.chat.command` и т.д.)
- **Проксирование команд в остальные сервисы по QUIC** — gateway открывает QUIC-соединение к нужному сервису (messages, guilds, files, ...) и пересылает envelope
- Relay voice control событий в `service_voice`

**Не делает:**
- Бизнес-логику (только маршрутизация)
- Хранение чего-либо (stateless, кроме активных соединений)

**Стек:** `lib_transport`, NATS, `lib_protocol`.

---

## service_files

Хранение и раздача файлов.

**Делает:**
- Presigned URL для загрузки в S3/MinIO (клиент грузит напрямую)
- Presigned URL для скачивания
- Регистрация метаданных (`filename`, `mime`, `size`, `hash`)
- Дедупликация по контентному хэшу (blake3)
- Генерация превью: thumbnails для изображений, waveform для аудио
- Проверка прав на чтение (через `service_guilds` / `service_messages`)

**Не делает:**
- Хранение байтов в Postgres (только метаданные; байты — в S3)
- Логику вложений (это `service_messages`)

**Стек:** QUIC (`lib_transport`), S3/MinIO, Postgres, Valkey.

---

## service_presence

Состояния пользователей в реальном времени.

**Делает:**
- Online / Idle / DND / Offline
- Typing-статус в каналах
- Активности («играет в...», «смотрит...»)
- TTL и heartbeat от `service_gateway`
- Fan-out изменения статуса подписчикам

**Не делает:**
- Хранение профилей (это `service_users`)
- Историю статусов

**Стек:** QUIC (`lib_transport`), Valkey (in-memory), NATS.

---

## service_notify

Доставка уведомлений.

**Делает:**
- Подписка на события: `MessageCreated` (упоминания), `FriendRequest`, `GuildInvite`
- Резолв получателей (кто упомянут, кто подписан на канал, у кого mute/DND)
- Доставка через APNs (iOS), FCM (Android), SMTP (email), in-app
- Ретраи, очереди, дедупликация
- Настройки уведомлений per-user (читает из `service_users`)

**Не делает:**
- UI (только доставка)
- Presence (это `service_presence`)

**Стек:** QUIC (`lib_transport`), NATS (consumer), Postgres, APNs/FCM/SMTP.

---

## service_search

Полнотекстовый поиск.

**Делает:**
- Подписка на `MessageCreated/Edited/Deleted`, `UserUpdated`, `GuildUpdated`
- Индексация в Millisearch
- Обработка `SearchQuery` от клиента
- Резолв прав (юзер ищет только в доступных каналах/чатах)
- Фильтры: author, channel, date range, has:file, mentions
- Пагинация результатов

**Не делает:**
- Хранение исходных данных (только индекс)
- CRUD сообщений/юзеров

**Стек:** QUIC (`lib_transport`), Millisearch (единый кластер, индексы `messages`/`users`/`guilds`), NATS.

---

## service_voice

SFU (Selective Forwarding Unit) для голосовых каналов.

**Делает:**
- Управление голосовыми комнатами
- Forwarding аудио-датаграмм между участниками
- Управление `SSRC`/`Slot` для каждого потока
- Jitter buffer, FEC, адаптация к сети
- Контроль состояния (mute, deafen, move между каналами)
- Интеграция с `service_guilds` для проверки прав на голосовой канал

**Не делает:**
- Аудио-обработку на клиенте (это `lib_audio` в клиенте)
- Запись/хранение голоса

**Стек:** `lib_transport` (datagrams), `lib_audio`, `lib_protocol`.

---

## Что не выделено в отдельные сервисы

- **Moderation** — баны/муты в `service_guilds` (server-level) и `service_users` (global). Автомодерация — в `service_messages`.
- **Bots/Integrations** — вебхуки в `service_messages`, OAuth-приложения в `service_auth`.
- **Read State** — в `service_messages`.
- **Audit** — в `service_guilds`.
- **API Gateway (HTTP)** — не нужен, HTTP только у `auth`.

---

## Инфраструктура

- **NATS / JetStream** — event bus. Команды в JetStream, события в Core NATS.
- **Postgres** — основное хранилище.
- **Valkey** — кэш, presence, sequence, read state.
- **S3 / MinIO** — файлы.
- **Millisearch** — поисковый индекс.
- **Prometheus / Loki / Tempo / Grafana** — observability.

---

## Взаимодействие

                    ┌─────────────────┐
   Browser ──HTTP──▶│  service_auth   │
                    └────────┬────────┘
                             │ QUIC (валидация токенов)
                             ▼
   Client ──QUIC──▶ ┌─────────────────┐
                    │ service_gateway │
                    └────────┬────────┘
                             │
        ┌────────────┬───────┼───────┬────────────┬────────────┐
        │ QUIC       │ QUIC  │ QUIC  │ QUIC       │ QUIC       │ NATS
        ▼            ▼       ▼       ▼            ▼            ▼
   ┌─────────┐ ┌─────────┐ ┌───────┐ ┌─────────┐ ┌────────┐ ┌──────────┐
   │messages │ │ guilds  │ │ users │ │  files  │ │ search │ │  notify  │
   └────┬────┘ └────┬────┘ └───┬───┘ └────┬────┘ └───┬────┘ └────┬─────┘
        │           │          │          │          │           │
        │ NATS      │ NATS     │ NATS     │ QUIC     │ NATS      │ NATS
        ▼           ▼          ▼          ▼          ▼           ▼
   ┌─────────┐ ┌─────────┐ ┌───────┐ ┌─────────┐ ┌────────┐ ┌──────────┐
   │presence │ │ search  │ │notify │ │messages │ │messages│ │  users   │
   └─────────┘ └─────────┘ └───────┘ └─────────┘ └────────┘ └──────────┘

   service_voice ◀── QUIC datagrams ── service_gateway

- **Client → Gateway (QUIC)** — единственный вход для real-time. Клиент открывает QUIC-соединение к `service_gateway`, аутентифицируется access-токеном от `service_auth`, открывает стримы по типам (`Control`, `Chat`, `File`, `Notification`, `Presence`, `VoiceControl`).
- **Browser → Auth (HTTP)** — единственный HTTP-вход. Только для OAuth2-flow: `/authorize`, `/login`, `/authorize/continue`, `/authorize/confirm`, `/token`, `/me`, `/health`.
- **Auth → Gateway (QUIC)** — gateway валидирует access-токен через `service_auth` по QUIC. Кэшируется на TTL токена.
- **Gateway → Сервисы (QUIC)** — gateway проксирует команды клиента в нужный сервис по QUIC. Определяет целевой сервис по `Envelope.service`:

  | `ServiceType`  | Куда идёт            |
  |----------------|----------------------|
  | `Chat`         | `service_messages`   |
  | `Collab`       | `service_messages`   |
  | `File`         | `service_files`      |
  | `Notification` | `service_notify`     |
  | `Presence`     | `service_presence`   |
  | `VoiceControl` | `service_voice`      |
  | `Gateway`      | сам gateway (control)|

- **Gateway → NATS (fan-out)** — gateway подписывается на `core.*.event` топики и рассылает события в стримы подписанных клиентов.
- **Сервис ↔ Сервис (QUIC)** — синхронные запросы в формате `Envelope<T>` поверх QUIC-стрима. Примеры: `messages → guilds` (права на канал), `files → guilds` (права на файл), `messages → files` (метаданные аттачмента), `users → search` (индексация).
- **Сервис → NATS (события)** — асинхронная публикация:

  | Источник           | Топик                | Подписчики                                        |
  |--------------------|----------------------|---------------------------------------------------|
  | `service_messages` | `core.chat.event`    | gateway, notify, search, presence                 |
  | `service_guilds`   | `core.guild.event`   | gateway, messages (инвалидация PermMask), search  |
  | `service_users`    | `core.user.event`    | gateway, notify, search                           |
  | `service_presence` | `core.presence.event`| gateway, notify                                   |
  | `service_auth`     | `core.auth.event`    | gateway (revoke сессии)                           |

- **JetStream (надёжные команды)** — для команд, которые нельзя потерять: `js.chat.command` → consumer `message-service`, `js.notification.command` → consumer `notify-service`, `js.file.command` → consumer `file-service`.
- **Voice (QUIC datagrams)** — `service_voice` общается с gateway через QUIC datagrams. Управление голосом (join/leave/mute) — через `VoiceControl` стрим.

**Правила:**
- Клиент общается **только с `service_gateway` по QUIC** (исключение — OAuth-редиректы в `service_auth` через браузер).
- Сервисы общаются **по QUIC** (синхронные запросы) или **через NATS** (асинхронные события).
- **HTTP внутри проекта не используется.**
- Прямых обращений в чужие БД нет — только через API сервиса.
- `PermMask` кэшируется в `service_messages`, инвалидация по `core.guild.event`.
- Service discovery обязателен (Consul/etcd или k8s DNS).
- Все обработчики команд идемпотентны (по `request_id` или `nonce`).
