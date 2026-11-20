# Полный гайдлайн по gateway

Привязан к твоим библиотекам (`lib_transport`, `lib_protocol`, `lib_nats`, `lib_auth`, `StateHandle`). Без абстракций — что писать, где, и почему.

---

## 0. Принципы (не нарушать)

1. **Один `ClientConnection` на QUIC-соединение.** Не на `user_id`, не на `session_id` — на **соединение**. Мультидевайс = N `ClientConnection`.
2. **Один handler на QUIC-стрим.** `ControlHandler`, `ChatHandler`, `PresenceHandler`, `NotificationHandler`, `FileHandler`.
3. **Один writer на state.** Каждая область (`ClientState`, `PresenceState`) — один `StateWriter`, много `StateReader`.
4. **Один NATS listener на gateway.** Не N listener'ов, не по listener'у на сервис.
5. **`try_send` в подшинах.** Никаких `send().await` — иначе один клиент блокирует всех.
6. **`Bytes` не копируем.** Только `clone()` (refcount++) если нужно нескольким получателям.
7. **`ControlHandler` — единственный**, кто делает handshake, auth, heartbeat, shutdown.
8. **Handlers не общаются напрямую.** Только через `StateHandle` (читают) и через NATS (события).
9. **`ClientState` — фазовая модель.** Не `is_authenticated: bool`, а `enum ClientPhase`.
10. **Пиши MVP, не прод.** Reconnect, backpressure, graceful shutdown — **после первого e2e**.

---

## 1. Структура проекта

```
gateway/
├── src/
│   ├── main.rs                — entry, QuicServer::run
│   ├── state/
│   │   ├── mod.rs             — GatewayState
│   │   ├── client.rs          — ClientState, ClientPhase
│   │   └── presence.rs        — PresenceState
│   ├── connection.rs          — handle_connection, accept_bi loop
│   ├── connection/
│   │   ├── mod.rs             — ClientConnection (бывш. UserActor)
│   │   ├── handler/
│   │   │   ├── mod.rs
│   │   │   ├── control.rs     — ControlHandler
│   │   │   ├── chat.rs        — ChatHandler
│   │   │   ├── presence.rs    — PresenceHandler
│   │   │   ├── notification.rs
│   │   │   └── file.rs
│   │   └── writer.rs          — writer_loop
│   ├── bus/
│   │   ├── mod.rs             — BusSet, dispatch
│   │   ├── chat.rs            — ChatBus
│   │   ├── presence.rs        — PresenceBus
│   │   ├── notification.rs
│   │   ├── file.rs
│   │   └── control.rs
│   ├── auth/
│   │   ├── mod.rs             — verify_token helper
│   │   └── key_store.rs       — KeyStore
│   ├── nats_listener.rs       — один listener, dispatch
│   └── error.rs               — GatewayError, Result
└── Cargo.toml
```

**Для MVP можно всё в 5-6 файлах.** Разложишь, когда вырастет. Но **примерно так** — структура правильная.

---

## 2. `GatewayState` — корневая структура

```rust
// state/mod.rs
use std::sync::Arc;
use dashmap::DashMap;
use lib_nats::NatsClient;
use lib_protocol::identifiers::{SessionId, UserId};
use tokio_util::sync::CancellationToken;

pub struct GatewayState {
    /// Уникальный id этого gateway-инстанса
    pub gateway_id: GatewayId,
    pub region: Region,

    /// NATS клиент
    pub nats: NatsClient,

    /// Публичные ключи auth-service
    pub key_store: Arc<KeyStore>,

    /// Активные соединения. Ключ — user_id, значение — Vec ClientConnection.
    /// Мультидевайс: один user_id → много соединений.
    pub connections: DashMap<UserId, Vec<Arc<ClientConnection>>>,

    /// Быстрый lookup по session_id (для reconnect/resume)
    pub session_index: DashMap<SessionId, Arc<ClientConnection>>,

    /// Быстрый lookup по conn.stable_id() (для attach стримов)
    pub conn_index: DashMap<usize, Arc<ClientConnection>>,

    /// Подшины
    pub buses: Arc<BusSet>,

    /// Shutdown signal для всего gateway
    pub shutdown: CancellationToken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GatewayId(pub u64);
```

**Почему `DashMap`, а не `RwLock<HashMap>`:** параллельные читатели + редкие записи. `DashMap` даёт lock-free-ish конкурентность без единой точки.

**Почему `Vec<Arc<ClientConnection>>` под `UserId`:** мультидевайс. Один юзер — три устройства — три `ClientConnection`.

---

## 3. `ClientState` — фазовое состояние

```rust
// state/client.rs
use lib_protocol::identifiers::{ClientId, SessionId, UserId};
use lib_protocol::{PermMask, Region, TrustLevel};
use lib_auth::payload::AccessPayload;

#[derive(Clone, Debug)]
pub struct ClientState {
    /// Идентификация
    pub client_id: ClientId,
    pub phase: ClientPhase,

    /// Открытые стримы (заполняется по мере attach)
    pub streams: OpenedStreams,

    /// Флаг закрытия (для реактивного shutdown всех handlers)
    pub closing: Option<CloseReason>,
}

#[derive(Clone, Debug)]
pub enum ClientPhase {
    /// Ещё не аутентифицирован
    Handshake,
    /// Аутентифицирован
    Active(AuthenticatedState),
    /// Закрывается
    Closing,
    /// Закрыт
    Closed,
}

#[derive(Clone, Debug)]
pub struct AuthenticatedState {
    pub user_id: UserId,
    pub session_id: SessionId,
    pub access: AccessPayload,
}

impl AuthenticatedState {
    pub fn perm_mask(&self) -> PermMask { self.access.perm_mask }
    pub fn region(&self) -> Region { self.access.region() }
    pub fn trust_level(&self) -> TrustLevel { self.access.trust_level() }
    pub fn has_permission(&self, mask: PermMask) -> bool {
        self.access.has_permission(mask)
    }
}

#[derive(Clone, Debug, Default)]
pub struct OpenedStreams {
    pub control: bool,
    pub chat: bool,
    pub presence: bool,
    pub notification: bool,
    pub file: bool,
}

#[derive(Clone, Debug)]
pub enum CloseReason {
    ClientClosed,
    ServerShutdown,
    TokenExpired,
    SlowClient,
    ProtocolError,
    Kicked,
}
```

**Ключевое:**

- **`ClientPhase` — enum**, а не `bool is_authenticated`. **Invalid states непредставимы.**
- **`AuthenticatedState`** — вся auth-информация **внутри** фазы. Нельзя прочитать `user_id`, если фаза `Handshake`.
- **`OpenedStreams` — флаги**. Редко меняются, читаются при broadcast.

**Читатели пишут:**

```rust
let state = self.state.get_arc();
let ClientPhase::Active(auth) = &state.phase else {
    return Err(Error::NotAuthenticated);
};
// auth.user_id, auth.access, auth.session_id — всё тут
```

**Компилятор гарантирует**, что `auth` есть. Никаких `unwrap()` на `Option<AccessPayload>`.

---

## 4. `ClientConnection` — владелец handlers

```rust
// connection/mod.rs
use std::sync::Arc;
use dashmap::DashMap;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

pub struct ClientConnection {
    pub quinn_conn: webtrans::quinn::Connection,
    pub connection_id: usize,

    /// Состояние клиента — single writer (ControlHandler), multi reader
    pub state: StateReader<ClientState>,
    pub state_writer: Mutex<StateWriter<ClientState>>,

    /// Presence — отдельная область, свой writer
    pub presence: StateReader<PresenceState>,
    pub presence_writer: Mutex<StateWriter<PresenceState>>,

    /// Shutdown signal
    pub shutdown: CancellationToken,

    /// Реестр handler'ов (какой стрим уже attach'нут)
    pub handlers: DashMap<StreamType, HandlerHandle>,

    /// Join handles для graceful shutdown
    pub tasks: Mutex<Vec<JoinHandle<()>>>,
}
```

**Почему `state_writer: Mutex<StateWriter>`:**

`StateWriter` **не `Sync`** (внутри `Arc<T>` shadow + `watch::Sender`). Но `modify`/`commit` — короткие (100 ns). `Mutex` берётся **только на время modify**, отпускается сразу.

**Альтернатива:** держать `StateWriter` в `ControlHandler` **напрямую** (не в `ClientConnection`), а `ClientConnection` — только `StateReader`. **Это чище** — `state_writer` живёт в **одном** handler'е, а не в shared.

**Рекомендую:** `state_writer` **в `ControlHandler`**. `ClientConnection` — только `StateReader`.

---

## 5. `handle_connection` — точка входа

```rust
// connection.rs
use lib_transport::stream::QuicStream;
use lib_protocol::types::StreamType;

pub async fn handle_connection(
    quinn_conn: webtrans::quinn::Connection,
    state: Arc<GatewayState>,
) -> Result<()> {
    let conn_id = quinn_conn.stable_id();

    // Создаём ClientConnection с начальным состоянием Handshake
    let connection = Arc::new(ClientConnection::new(quinn_conn.clone(), conn_id));
    state.conn_index.insert(conn_id, connection.clone());

    // Принимаем стримы
    let result = accept_streams_loop(connection.clone(), state.clone()).await;

    // Cleanup
    connection.shutdown.cancel();
    state.conn_index.remove(&conn_id);
    if let Some(ClientPhase::Active(auth)) = connection.phase() {
        state.session_index.remove(&auth.session_id);
        remove_from_connections(&state, auth.user_id, &connection);
    }

    result
}

async fn accept_streams_loop(
    connection: Arc<ClientConnection>,
    state: Arc<GatewayState>,
) -> Result<()> {
    loop {
        tokio::select! {
            biased;

            _ = connection.shutdown.cancelled() => break,
            _ = connection.quinn_conn.closed() => break,

            res = QuicStream::accept_bi_with_type(&connection.quinn_conn) => {
                let (typ, send, recv) = match res {
                    Ok(v) => v,
                    Err(e) => {
                        debug!("accept_bi error: {e}");
                        break;
                    }
                };
                attach_handler(typ, send, recv, connection.clone(), state.clone()).await?;
            }
        }
    }
    Ok(())
}

async fn attach_handler(
    typ: StreamType,
    send: webtrans::quinn::SendStream,
    recv: webtrans::quinn::RecvStream,
    connection: Arc<ClientConnection>,
    state: Arc<GatewayState>,
) -> Result<()> {
    match typ {
        StreamType::Control => {
            let handler = ControlHandler::new(send, recv, connection.clone(), state.clone());
            let handle = tokio::spawn(handler.run());

            // ControlHandler живёт до разрыва соединения
            let tasks = connection.tasks.lock().await;
            tasks.push(handle);

            // Регистрируем что стрим открыт
            connection.set_stream_opened(StreamType::Control).await?;
        }
        other => {
            // Валидация: control должен быть первым
            if !connection.is_stream_opened(StreamType::Control) {
                return Err(GatewayError::StreamBeforeControl);
            }

            // Диспатч в соответствующий handler
            let handle = match other {
                StreamType::Chat => {
                    let handler = ChatHandler::new(send, recv, connection.clone(), state.clone());
                    tokio::spawn(handler.run())
                }
                StreamType::Presence => {
                    let handler = PresenceHandler::new(send, recv, connection.clone(), state.clone());
                    tokio::spawn(handler.run())
                }
                StreamType::Notification => {
                    let handler = NotificationHandler::new(send, recv, connection.clone(), state.clone());
                    tokio::spawn(handler.run())
                }
                StreamType::File => {
                    let handler = FileHandler::new(send, recv, connection.clone(), state.clone());
                    tokio::spawn(handler.run())
                }
                _ => return Err(GatewayError::UnsupportedStreamType(other)),
            };

            let mut tasks = connection.tasks.lock().await;
            tasks.push(handle);

            connection.set_stream_opened(other).await?;
        }
    }
    Ok(())
}
```

**Что важно:**

1. **`stable_id()` — ключ для `conn_index`.** `accept_streams_loop` знает `connection` — но новый стрим приходит **извне** цикла (через `accept_bi_with_type`). `connection` **уже в скоупе** — ок.
2. **Первый стрим — `ControlHandler`.** Остальные — только после.
3. **Каждый handler — отдельная `tokio::task`.** Параллельно.
4. **Cleanup в конце** — при разрыве соединения.

---

## 6. `ControlHandler` — единственный writer

```rust
// connection/handler/control.rs
pub struct ControlHandler {
    reader: ControlReader,
    writer: ControlWriter,
    connection: Arc<ClientConnection>,
    state: Arc<GatewayState>,

    /// Единственный writer ClientState
    state_writer: StateWriter<ClientState>,
}

impl ControlHandler {
    pub async fn run(mut self) -> Result<()> {
        // 1. Первое сообщение — Connect
        let connect = self.receive_connect().await?;

        // 2. Верификация токена
        let access = verify_token(&connect.auth_token, &self.state.key_store).await?;

        // 3. Replay / reconnect check
        self.handle_replay(&access).await?;

        // 4. Регистрация
        self.register(&access).await?;

        // 5. ServerHello
        self.send_server_hello(&access, &connect.wanted_streams).await?;

        // 6. Основной loop — heartbeat, control commands
        self.control_loop().await
    }

    async fn receive_connect(&mut self) -> Result<ControlCommand> {
        let bytes = self.reader.receive_bytes().await?
            .ok_or(GatewayError::Eof)?;
        let (header, payload) = Envelope::<Bytes>::split(&bytes)?;

        match header.kind {
            EnvelopeKind::Command(CommandType::Connect) => {
                decode::<ControlCommand>(&payload).map_err(Into::into)
            }
            _ => Err(GatewayError::ExpectedConnect),
        }
    }

    async fn register(&mut self, access: &AccessPayload) -> Result<()> {
        let user_id = access.user_id.ok_or(GatewayError::AnonymousNotAllowed)?;

        // Обновляем state — переход в Active
        self.state_writer.modify(|s| {
            s.phase = ClientPhase::Active(AuthenticatedState {
                user_id,
                session_id: access.session_id,
                access: access.clone(),
            });
        })?;

        // Регистрация в индексах gateway
        self.state.connections
            .entry(user_id)
            .or_default()
            .push(self.connection.clone());

        self.state.session_index
            .insert(access.session_id, self.connection.clone());

        // Подписки на подшины (для нужных стримов)
        // ВАЖНО: подписки делаются когда клиент ОТКРЫВАЕТ стрим,
        // а не когда аутентифицируется. См. ChatHandler.

        Ok(())
    }

    async fn send_server_hello(
        &mut self,
        access: &AccessPayload,
        wanted: &StreamTypeMask,
    ) -> Result<()> {
        let hello = ControlEvent::ServerHello {
            user_id: access.user_id.unwrap(),
            session_id: access.session_id,
            server_time: now_secs(),
            heartbeat_interval: 30,
            opened_streams: vec![],  // клиент сам откроет
            protocol_versions: ProtocolVersions { min: 1, max: 1, current: 1 },
            perm_mask: access.perm_mask,
        };

        let env = Envelope::new(
            ServiceType::Control,
            EnvelopeKind::Event(EventType::ServerHello),
            hello,
        );
        self.writer.send_message(&env).await?;
        Ok(())
    }

    async fn control_loop(&mut self) -> Result<()> {
        let mut heartbeat = tokio::time::interval(Duration::from_secs(30));
        let mut last_pong = Instant::now();

        loop {
            tokio::select! {
                biased;

                _ = self.connection.shutdown.cancelled() => break,

                _ = heartbeat.tick() => {
                    self.send_ping().await?;

                    if last_pong.elapsed() > Duration::from_secs(90) {
                        warn!("heartbeat timeout");
                        self.connection.close(CloseReason::ProtocolError).await;
                        break;
                    }
                }

                msg = self.reader.receive_message::<ControlCommand>() => {
                    match msg? {
                        Some(m) => self.handle_control_command(m).await?,
                        None => break,
                    }
                }
            }
        }

        Ok(())
    }

    async fn handle_control_command(&mut self, msg: Message<ControlCommand>) -> Result<()> {
        match msg.envelope.kind {
            EnvelopeKind::Command(CommandType::Pong) => {
                // last_pong обновить — но он локальный
                // для MVP — можно в state
            }
            EnvelopeKind::Command(CommandType::UpdatePresence) => {
                // НЕ обрабатывается тут — это PresenceHandler
            }
            _ => {}
        }
        Ok(())
    }
}
```

**Ключевое:**

1. **`ControlHandler` — владеет `StateWriter`.** Единственный, кто пишет.
2. **`register` — обновляет state, индексы gateway.** Никаких подписок на подшины здесь — только когда клиент **откроет** стрим.
3. **`control_loop` — только heartbeat, ping/pong, служебные.** Все остальные команды — **в других handler'ах**.

---

## 7. `ChatHandler` — пример data-handler

```rust
// connection/handler/chat.rs
pub struct ChatHandler {
    reader: ChatReader,
    writer: ChatWriter,
    connection: Arc<ClientConnection>,
    state: Arc<GatewayState>,

    /// Отдельный rx для writer'а
    rx: Option<mpsc::Receiver<Bytes>>,
}

impl ChatHandler {
    pub async fn run(mut self) -> Result<()> {
        // 1. Ждём фазы Active
        let active = self.connection.state
            .wait_for(|s| matches!(s.phase, ClientPhase::Active(_)))
            .await;

        // 2. Проверка разрешений
        let ClientPhase::Active(auth) = &active.phase else {
            return Err(Error::NotAuthenticated);
        };
        if !auth.has_permission(PERM_CHAT) {
            return Err(Error::Forbidden);
        }

        // 3. Создаём канал для writer'а
        let (tx, rx) = mpsc::channel(CHAT_BUFFER_SIZE);
        self.rx = Some(rx);

        // 4. Подписка в ChatBus
        self.state.buses.chat.subscribe(auth.user_id, tx);

        // 5. Запускаем два loop'а: читаем от клиента, пишем клиенту
        let user_id = auth.user_id;
        let shutdown = self.connection.shutdown.clone();

        // Writer loop — NATS → клиент
        let (writer_loop, reader_loop) = tokio::join!(
            self.run_writer_loop(),
            self.run_reader_loop(user_id),
        );

        // Отписка
        self.state.buses.chat.unsubscribe(user_id);

        writer_loop?;
        reader_loop?;
        Ok(())
    }

    async fn run_reader_loop(&mut self, user_id: UserId) -> Result<()> {
        loop {
            tokio::select! {
                biased;

                _ = self.connection.shutdown.cancelled() => break,

                msg = self.reader.receive_bytes() => {
                    let bytes = match msg {
                        Ok(Some(b)) => b,
                        Ok(None) => break,
                        Err(e) => { warn!("chat read error: {e}"); break; }
                    };

                    // Валидация Envelope
                    let (header, _) = match Envelope::<Bytes>::split(&bytes) {
                        Ok(v) => v,
                        Err(e) => { warn!("bad envelope: {e}"); continue; }
                    };
                    if header.service != ServiceType::Chat {
                        warn!("service mismatch on chat stream");
                        continue;
                    }

                    // Оборачиваем в NatsMessage с sender из auth
                    let nats_msg = NatsMessage::new_command(
                        ServiceType::Chat,
                        SenderId::User(user_id),
                        RecipientId::Broadcast,
                        bytes,
                    );

                    // Публикуем
                    let subject = "chat.command";
                    if let Err(e) = self.state.nats
                        .publish_raw(subject, encode(&nats_msg))
                        .await
                    {
                        warn!("nats publish failed: {e}");
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    async fn run_writer_loop(&mut self) -> Result<()> {
        let rx = self.rx.as_mut().ok_or(GatewayError::NoChannel)?;

        loop {
            tokio::select! {
                biased;

                _ = self.connection.shutdown.cancelled() => break,

                // Реактивно ждём closing в state
                _ = self.connection.state.wait_for(|s| s.closing.is_some()) => {
                    break;
                }

                bytes = rx.recv() => {
                    let Some(bytes) = bytes else { break };
                    if self.writer.send_raw(&bytes).await.is_err() { break; }
                    if self.writer.flush().await.is_err() { break; }
                }
            }
        }
        Ok(())
    }
}
```

**Ключевое:**

1. **`wait_for(Active)`** — ждём пока control аутентифицирует. Реактивно, без polling.
2. **Подписка в `ChatBus`** — при attach стрима, не при auth.
3. **`Reader loop` — клиент → NATS.** Zero-copy: bytes идут в NATS как есть.
4. **`Writer loop` — NATS → клиент.** Реактивно ждёт `closing`.
5. **Отписка в конце.**

**Остальные handler'ы — по этой же схеме:** `PresenceHandler`, `NotificationHandler`, `FileHandler`. Различия:

- Разные `StreamType` (при открытии стрима)
- Разные подшины (`PresenceBus`, `NotificationBus`, ...)
- Разные buffer size
- Разные разрешения (`PERM_PRESENCE`, `PERM_FILE`, ...)
- `PresenceHandler` — **свой `StateWriter<PresenceState>`**, не только reader

---

## 8. Подшины

```rust
// bus/mod.rs
use dashmap::DashMap;

pub struct BusSet {
    pub chat: ChatBus,
    pub presence: PresenceBus,
    pub notification: NotificationBus,
    pub file: FileBus,
    pub control: ControlBus,
}

impl BusSet {
    pub fn new() -> Self {
        Self {
            chat: ChatBus::new(),
            presence: PresenceBus::new(),
            notification: NotificationBus::new(),
            file: FileBus::new(),
            control: ControlBus::new(),
        }
    }

    pub fn dispatch(&self, msg: NatsMessage<Core>) -> Result<()> {
        match msg.target {
            ServiceType::Chat => self.chat.publish(msg),
            ServiceType::Presence => self.presence.publish(msg),
            ServiceType::Notification => self.notification.publish(msg),
            ServiceType::File => self.file.publish(msg),
            ServiceType::Control => self.control.publish(msg),
            ServiceType::Voice => Ok(()),  // voice идёт через SFU
        }
    }
}
```

### `ChatBus`

```rust
// bus/chat.rs
use dashmap::DashMap;
use tokio::sync::mpsc;

pub struct ChatBus {
    subscribers: DashMap<UserId, mpsc::Sender<Bytes>>,
}

impl ChatBus {
    pub fn new() -> Self {
        Self {
            subscribers: DashMap::new(),
        }
    }

    pub fn subscribe(&self, user_id: UserId, tx: mpsc::Sender<Bytes>) {
        self.subscribers.insert(user_id, tx);
    }

    pub fn unsubscribe(&self, user_id: UserId) {
        self.subscribers.remove(&user_id);
    }

    pub fn publish(&self, msg: NatsMessage<Core>) -> Result<()> {
        match msg.recipient {
            RecipientId::UserId(id) => {
                if let Some(tx) = self.subscribers.get(&id) {
                    if tx.try_send(msg.payload).is_err() {
                        // Переполнение или канал закрыт
                        // Для MVP — просто дроп
                        // TODO: метрика
                    }
                }
                // Нет tx — юзер не на этом gateway
            }
            RecipientId::Broadcast => {
                for entry in self.subscribers.iter() {
                    let _ = entry.value().try_send(msg.payload.clone());
                }
            }
            RecipientId::SessionId(_) | RecipientId::ConnectionId(_) | RecipientId::StreamId(_) => {
                // TODO: позже
            }
        }
        Ok(())
    }
}
```

**Что важно:**

1. **`try_send`, не `send().await`.** Не блокируем подшину.
2. **`msg.payload.clone()`** для broadcast — `Bytes::clone` = refcount++, не копия данных.
3. **`DashMap` подписчиков** — параллельный доступ без внешних блокировок.

**Остальные подшины — copy-paste.** Различия:

- `PresenceBus`: buffer 64, policy Drop
- `NotificationBus`: buffer 256
- `FileBus`: buffer 32
- `ControlBus`: buffer 256

**Не пиши generic `Bus<T>`.** Copy-paste 5 раз. Потом вынесешь в макрос, если захочется. Преждевременная абстракция хуже copy-paste.

---

## 9. NATS listener

```rust
// nats_listener.rs
pub async fn run(state: Arc<GatewayState>) -> Result<()> {
    // Подписка на всё, что адресовано юзерам
    let mut user_sub = state.nats.subscribe_raw("user.>").await?;
    let mut channel_sub = state.nats.subscribe_raw("channel.>").await?;

    loop {
        tokio::select! {
            biased;

            _ = state.shutdown.cancelled() => break,

            maybe_msg = user_sub.next() => {
                let Some(msg) = maybe_msg else { break };
                if let Err(e) = dispatch_msg(&state, msg.payload).await {
                    warn!("dispatch failed: {e}");
                }
            }

            maybe_msg = channel_sub.next() => {
                let Some(msg) = maybe_msg else { break };
                if let Err(e) = dispatch_msg(&state, msg.payload).await {
                    warn!("channel dispatch failed: {e}");
                }
            }
        }
    }
    Ok(())
}

async fn dispatch_msg(state: &GatewayState, payload: Bytes) -> Result<()> {
    let msg = NatsMessage::<Core>::from_bytes(payload)?;
    state.buses.dispatch(msg)
}
```

**Один listener, два sub'а, dispatch по `target`.** Просто и быстро.

**Когда упрёшься в трафик** — разделишь на `user.{id}.chat` / `user.{id}.presence` и gateway будет подписываться точечно. **Для MVP — как выше.**

---

## 10. `writer_loop` — не нужен как отдельный модуль

Writer-loop **внутри каждого handler'а**. Не выноси в отдельный модуль — это часть `ChatHandler::run_writer_loop`.

**Исключение:** если 5 handler'ов **повторяют** один и тот же код — тогда вынеси в generic. Но не сразу.

---

## 11. `KeyStore`

```rust
// auth/key_store.rs
pub struct KeyStore {
    keys: RwLock<HashMap<KeyId, [u8; 32]>>,
    nats: NatsClient,
}

impl KeyStore {
    pub fn new(nats: NatsClient) -> Self {
        Self {
            keys: RwLock::new(HashMap::new()),
            nats,
        }
    }

    /// Получить ключ по key_id. Загружает из auth-service при miss.
    pub async fn get(&self, key_id: KeyId) -> Option<[u8; 32]> {
        // Fast path
        if let Some(k) = self.keys.read().unwrap().get(&key_id) {
            return Some(*k);
        }

        // Slow path: request-reply к auth-service
        self.refresh().await.ok()?;
        self.keys.read().unwrap().get(&key_id).copied()
    }

    async fn refresh(&self) -> Result<()> {
        // NATS request-reply: "auth.keys.get"
        // Ответ: HashMap<KeyId, [u8; 32]>
        let request = Bytes::from_static(b""); // пустой запрос
        let response = self.nats
            .request("auth.keys.get", request)
            .await
            .map_err(|e| Error::KeyRefreshFailed(e.to_string()))?;

        let keys: HashMap<KeyId, [u8; 32]> = decode(&response.payload)?;
        *self.keys.write().unwrap() = keys;
        Ok(())
    }

    /// Фоновая задача: refresh раз в 5 минут
    pub async fn refresh_loop(self: Arc<Self>, shutdown: CancellationToken) {
        let mut interval = tokio::time::interval(Duration::from_secs(300));
        loop {
            tokio::select! {
                _ = shutdown.cancelled() => break,
                _ = interval.tick() => {
                    if let Err(e) = self.refresh().await {
                        warn!("key refresh failed: {e}");
                    }
                }
            }
        }
    }
}
```

**Что нужно:**

1. **`NatsClient::request`** — если у тебя его нет, добавь. Или используй `async_nats::Client::request` напрямую.
2. **auth-service должен отвечать** на `auth.keys.get`. Проверь что такой subject есть.
3. **Для MVP** — можно захардкодить ключ. `KeyStore` — на 2-й день, после первого успешного handshake.

### `verify_token` helper

```rust
// auth/mod.rs
pub async fn verify_token(
    token_bytes: &Bytes,
    key_store: &KeyStore,
) -> Result<AccessPayload> {
    let token = Token::from_bytes(token_bytes.clone())?;
    let key_id = token.key_id();

    let public_key = key_store.get(key_id).await
        .ok_or(GatewayError::UnknownKeyId(key_id))?;

    match token.verify_parse(&public_key)? {
        Payload::Access(a) => Ok(a),
        _ => Err(GatewayError::ExpectedAccessToken),
    }
}
```

---

## 12. `main.rs` — точка входа

```rust
#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt::init();

    // 1. TLS, QUIC server
    let quic_server = QuicServer::new(
        "0.0.0.0:4433".parse()?,
        Path::new("certs/cert.pem"),
        Path::new("certs/key.pem"),
    ).await?;

    // 2. NATS
    let nats = async_nats::connect("nats://localhost:4222").await?;
    let js = async_nats::jetstream::new(nats.clone());
    let nats_client = NatsClient::new(nats, js);

    // 3. KeyStore
    let key_store = Arc::new(KeyStore::new(nats_client.clone()));
    let shutdown = CancellationToken::new();
    tokio::spawn(key_store.clone().refresh_loop(shutdown.clone()));

    // 4. GatewayState
    let state = Arc::new(GatewayState {
        gateway_id: GatewayId(rand::random()),
        region: Region::Russia,
        nats: nats_client,
        key_store,
        connections: DashMap::new(),
        session_index: DashMap::new(),
        conn_index: DashMap::new(),
        buses: Arc::new(BusSet::new()),
        shutdown: shutdown.clone(),
    });

    // 5. NATS listener — отдельная task
    tokio::spawn(nats_listener::run(state.clone()));

    // 6. QUIC server — основной loop
    let state_clone = state.clone();
    let handler = move |conn, state: Arc<GatewayState>| {
        let state = state.clone();
        async move {
            connection::handle_connection(conn, state).await
        }
    };

    tokio::select! {
        res = quic_server.run(handler, state_clone) => {
            if let Err(e) = res {
                error!("server error: {e}");
            }
        }
        _ = tokio::signal::ctrl_c() => {
            info!("shutting down");
            state.shutdown.cancel();
        }
    }

    Ok(())
}
```

**Порядок важен:**

1. QUIC server поднимается **до** NATS — быстрее старт.
2. `KeyStore` — **до** `GatewayState` — он его использует.
3. NATS listener — **отдельная task**, не блокирует main.
4. `ctrl_c` → `shutdown.cancel()` → все tasks завершаются.

---

## 13. Что **оставить на потом** (не делать в MVP)

1. **Reconnect / session resume.** Клиент потерял сеть → новое соединение → тот же user_id. Пока — просто новый `ClientConnection`, старый закрывается по таймауту.
2. **Backpressure → disconnect.** `try_send` возвращает `Err(Full)` → пока **дропаем**. Позже — `ActorCommand::ForceDisconnect` в `ClientConnection` через control-канал.
3. **Broadcast в большие каналы.** Для MVP — `for tx in subscribers { tx.try_send() }`. Позже — reverse index `channel_id → Vec<UserId>` + точечная доставка.
4. **Graceful shutdown.** Сейчас — `shutdown.cancel()` → все tasks выходят. Позже — отправить клиентам `ServerShutdown` + дать время на переподключение.
5. **Метрики Prometheus.** Позже.
6. **Rate limiting.** Позже.
7. **JetStream для offline-доставки.** Позже.
8. **KeyStore с ротацией.** Для MVP — захардкодить ключ.
9. **Stream priorities** (`set_priority` в QUIC). Позже.
10. **`From<StreamType> for ServiceType`.** Добавь, если нужен — 20 строк.

---

## 14. Порядок реализации

**День 1-2: фундамент**

1. `GatewayState`, `ClientState`, `ClientPhase`
2. `ClientConnection` (пока без handlers)
3. `handle_connection` — accept loop
4. `BusSet` — пустой, только структура

**День 3-4: control** 5. `ControlHandler` — handshake, auth, ServerHello 6. `KeyStore` — с хардкодом ключа 7. E2E-тест: клиент подключается, получает ServerHello

**День 5-6: chat** 8. `ChatHandler` — reader + writer loops 9. `ChatBus` — subscribe/publish 10. NATS listener — dispatch 11. E2E-тест: клиент шлёт сообщение → NATS → обратно

**День 7-9: остальные сервисы** 12. `PresenceHandler` + `PresenceBus` 13. `NotificationHandler` + `NotificationBus` 14. `FileHandler` + `FileBus` 15. `ControlBus` — для server-push control-событий

**День 10-11: redis / интеграция** 16. Redis (session, jti, presence) 17. Chat-service MVP (первое плечо) 18. E2E-тест: два клиента в одном канале

**День 12-14: hardening** 19. Backpressure → disconnect 20. Метрики через `tracing` 21. Graceful shutdown

**После MVP:**

- Reconnect
- JetStream
- Rate limiting
- Federation (гильдии на разных нодах)

---

## 15. Чеклист «готов ли gateway»

- [ ] `GatewayState` создаётся, содержит NATS, KeyStore, buses
- [ ] `handle_connection` принимает соединения, не падает на пустом accept
- [ ] `ControlHandler` делает handshake, отправляет `ServerHello`
- [ ] `StateHandle<ClientState>` обновляется при auth
- [ ] `ChatHandler` открывается при accept, ждёт `Active`
- [ ] Reader-loop читает из QUIC, публикует в NATS
- [ ] NATS listener читает из NATS, dispatches в `ChatBus`
- [ ] `ChatBus` доставляет в `mpsc` клиента
- [ ] Writer-loop читает из `mpsc`, пишет в QUIC
- [ ] E2E: клиент A → gateway → NATS → gateway → клиент B
- [ ] `ctrl_c` → shutdown, все tasks завершаются
- [ ] Нет `Mutex` в hot path (только `Mutex<StateWriter>` при modify)
- [ ] `try_send` везде в подшинах
- [ ] Нет `unwrap()` в продакшн-путях

**Когда все галочки — MVP готов.**

---

## 16. Что **не надо** делать сейчас

- **Рефакторить библиотеки.** `lib_transport`, `lib_protocol`, `lib_nats`, `lib_auth`, `StateHandle` — готовы.
- **Добавлять `From<StreamType> for ServiceType`** — если не нужен.
- **Оптимизировать парсинг.** 33 ns / 59 ns — достаточно.
- **Писать generic `Bus<T>`.** Copy-paste 5 раз быстрее и понятнее.
- **Graceful shutdown.** `ctrl_c` + `CancellationToken` хватит для MVP.
- **Метрики.** `tracing` хватит.
- **Fuzz-тесты.** После MVP.
- **Rate limiting.** После первого релиза.

---

## Итог

**Что у тебя есть:**

- Транспорт (`lib_transport`)
- Протокол (`lib_protocol`)
- NATS (`lib_nats`)
- Auth (`lib_auth`)
- Состояние (`StateHandle`)

**Что нужно написать:**

- `GatewayState` — центральная структура (~100 строк)
- `ClientState` / `ClientPhase` — фазовое состояние (~80 строк)
- `ClientConnection` — владелец handlers (~150 строк)
- `handle_connection` + accept loop (~100 строк)
- `ControlHandler` — handshake + auth (~200 строк)
- `ChatHandler` + 4 других handler'а (~300 строк суммарно)
- `BusSet` + 5 подшин (~250 строк, copy-paste)
- `NATS listener` (~50 строк)
- `KeyStore` (~100 строк)
- `main.rs` (~80 строк)

**Итого: ~1400 строк нового кода в gateway. Библиотеки — не трогаешь.**

**Порядок:** control → chat → остальные. **E2E после chat** — это вертикальный срез, дальше копируешь паттерн.

**Начинай с `GatewayState` + `handle_connection` + `ControlHandler`.** Как только клиент получит `ServerHello` — ты знаешь, что всё работает. Дальше — легко.
