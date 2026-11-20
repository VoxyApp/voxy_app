# Архитектурный манифест Voxy (Production Edition)

Документ фиксирует итоговые архитектурные решения, принципы построения слоев и конкретные примеры взаимодействия между компонентами десктопного клиента **Voxy**.

---

## 1. Фундаментальные решения и правила

### 1.1. Изоляция потоков (Concurrency Model)

1. **UI-поток (`eframe` / `egui 0.36`)**:

- Работает на частоте монитора (60–144+ FPS).
- **Строго запрещено:** `std::sync::Mutex`, `RwLock`, `block_on`, блокирующие вызовы `.recv()`, запуск Tokio Runtime в UI-потоке.
- **Фаза `logic()**`: неблокирующий дренаж входящей шины (`try_recv()`), коммит обновлений темы/настроек, сброс накопленных событий `pending_events` в шину.
- **Фаза `ui()**`: чтение неизменяемых снимков через `Arc`, чистый рендеринг, сбор действий пользователя.

2. **Шина `lib_bus` (`std::thread`)**:

- Построена на `crossfire::select::Multiplex` со взвешенным приоритетом (управляющие команды `COMMAND_WEIGHT = 256` опережают тяжелый поток данных `DATA_WEIGHT = 1`).
- Пассивно блокируется на селекторе, потребляя **0% CPU** в режиме простоя.

3. **Акторы данных (`ChatActor`, `GuildActor`, `FileRegistry`) (`std::thread`)**:

- Реализуют единый трейт жизненного цикла `HandlerSync`.
- Владеют собственными локальными структурами данных (`BTreeMap`).
- Батчат обновления: публикация снапшота и вызов `ctx.request_repaint()` происходят **один раз на пачку обработанных событий**, а не на каждое сообщение.

4. **Сетевой слой (`lib_transport`) (`tokio::task`)**:

- Живет в отдельном многопоточном рантайме Tokio.
- Мультиплексирует стримы (чат, файлы, присутствие) и датаграммы (голос).
- Не использует поллинг (`sleep(1ms)`): задачи отправки спят на `.recv().await`.

5. **Аудио-движок (`lib_media` + `vibraudio`) (`std::thread` с Realtime MMCSS)**:

- Полностью изолирован от графики и сетевого планировщика.
- Обмен с микрофоном/динамиками — через lock-free ring-буферы.
- Управление из UI — строго через асинхронные команды в шину (`AudioCtl::Mute`, `AudioCtl::SetVolume`).

---

### 1.2. Разделение потоков данных

| Критерий     | Поток событий (`lib_bus`)                         | Состояние (`StateHandle`)                | Снимки данных (Snapshots)            |
| ------------ | ------------------------------------------------- | ---------------------------------------- | ------------------------------------ |
| **Суть**     | Факты во времени («Сообщение отправлено», «Клик») | Глобальная конфигурация («Текущая тема») | Данные экрана («История сообщений»)  |
| **Доставка** | Каждое событие каждому подписчику (FIFO)          | Последнее актуальное значение            | Последний снимок открытого контекста |
| **Примитив** | `crossfire::spsc` + `Multiplex`                   | `tokio::sync::watch` + `Arc<T>`          | `watch::Sender<Arc<BTreeMap<...>>>`  |
| **Частота**  | Высокая (всплески)                                | Низкая (редкие изменения)                | По факту изменений активного экрана  |

---

## 2. Спецификация контрактов и компонентов

### 2.1. Шина событий: `AppEvent`

События должны быть компактными (до 64 байт). Все тяжелые тела (текст, байты файлов) оборачиваются в `Arc` или `Bytes`.

```rust
use std::sync::Arc;
use bytes::Bytes;
use lib_protocol::identifiers::{ChannelId, MessageId, UserId};

#[derive(Debug, Clone)]
pub enum AppEvent {
    // Чат
    MessageReceived { channel_id: ChannelId, msg: Arc<Message> },
    MessageEdited   { channel_id: ChannelId, msg_id: MessageId, new_text: Arc<str> },
    MessageDeleted  { channel_id: ChannelId, msg_id: MessageId },
    TypingStarted   { channel_id: ChannelId, user_id: UserId },

    // Действия пользователя из UI
    SendChatMessage { channel_id: ChannelId, text: Arc<str>, nonce: u64 },
    OpenChannel     { channel_id: ChannelId },
    MoveCard        { card_id: u64, target_tab_id: u32 },

    // Голос и медиа (легковесные сигналы для UI)
    VoiceActivity   { user_id: UserId, is_speaking: bool },
    SetMicMuted     { muted: bool },

    // Файлы
    FileRequest     { uri: Arc<str> },
    FileUpdated     { uri: Arc<str>, version: u64, bytes: Bytes },

    // Конфигурация и жизненный цикл
    ChangeTheme     { theme_id: ThemeId },
    Shutdown,
}

```

---

### 2.2. Безопасный Copy-on-Write `StateHandle`

Исключает UB и ручное приведение сырых указателей: `Arc::make_mut` внутри стандартной библиотеки сам проверяет счетчик ссылок и возвращает существующий мутабельный указатель без клонирования, если ссылка уникальна.

```rust
use std::sync::Arc;
use tokio::sync::watch;

#[derive(Debug)]
pub enum StateError {
    NoReceivers,
}

pub struct StateWriter<T: Clone + Send + Sync + 'static> {
    tx: watch::Sender<Arc<T>>,
    shadow: Arc<T>,
}

impl<T: Clone + Send + Sync + 'static> StateWriter<T> {
    pub fn new(tx: watch::Sender<Arc<T>>) -> Self {
        let shadow = tx.borrow().clone();
        Self { tx, shadow }
    }

    /// Безопасная COW-модификация
    #[inline]
    pub fn begin_modify(&mut self) -> &mut T {
        Arc::make_mut(&mut self.shadow)
    }

    #[inline]
    pub fn commit(&mut self) -> Result<(), StateError> {
        self.tx.send(self.shadow.clone()).map_err(|_| StateError::NoReceivers)
    }

    pub fn rollback(&mut self) {
        self.shadow = self.tx.borrow().clone();
    }

    pub fn modify<F: FnOnce(&mut T)>(&mut self, f: F) -> Result<(), StateError> {
        f(self.begin_modify());
        self.commit()
    }

    pub fn set(&mut self, value: T) -> Result<(), StateError> {
        self.shadow = Arc::new(value);
        self.commit()
    }

    #[inline]
    pub fn get_arc(&self) -> Arc<T> {
        self.tx.borrow().clone()
    }

    pub fn subscribe(&self) -> StateReader<T> {
        StateReader { rx: self.tx.subscribe() }
    }
}

#[derive(Clone, Debug)]
pub struct StateReader<T: Clone + Send + Sync + 'static> {
    rx: watch::Receiver<Arc<T>>,
}

impl<T: Clone + Send + Sync + 'static> StateReader<T> {
    #[inline]
    pub fn get_arc(&self) -> Arc<T> {
        self.rx.borrow().clone()
    }
}

```

---

## 3. Примеры реализации компонентов

### 3.1. Паттерн `ChatActor`: батчинг и публикация снимка

```rust
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use tokio::sync::watch;
use lib_protocol::identifiers::{ChannelId, MessageId};

pub struct ChatActor {
    // Вся история: канал -> упорядоченная мапа сообщений
    channels: HashMap<ChannelId, Arc<BTreeMap<MessageId, Arc<Message>>>>,
    active_channel: ChannelId,

    // Канал публикации снимка активного экрана в UI
    active_snapshot_tx: watch::Sender<Arc<BTreeMap<MessageId, Arc<Message>>>>,

    bus_rx: crossfire::Rx<AppEvent>,
    egui_ctx: egui::Context,
}

impl ChatActor {
    pub fn run_loop(&mut self) {
        loop {
            // Блокируемся на первом сообщении, чтобы не жечь CPU
            match self.bus_rx.recv() {
                Ok(first_event) => {
                    let mut active_dirty = self.apply_event(first_event);

                    // Дренируем всю остальную пачку без блокировки
                    while let Ok(event) = self.bus_rx.try_recv() {
                        if self.apply_event(event) {
                            active_dirty = true;
                        }
                    }

                    // Если активный чат изменился — отдаем срез в UI и будим один раз
                    if active_dirty {
                        if let Some(snapshot) = self.channels.get(&self.active_channel) {
                            let _ = self.active_snapshot_tx.send(snapshot.clone());
                            self.egui_ctx.request_repaint();
                        }
                    }
                }
                Err(_) => break, // Шина закрыта — выходим
            }
        }
    }

    fn apply_event(&mut self, event: AppEvent) -> bool {
        match event {
            AppEvent::MessageReceived { channel_id, msg } => {
                let channel_tree = self.channels.entry(channel_id).or_default();
                Arc::make_mut(channel_tree).insert(msg.id, msg);
                channel_id == self.active_channel
            }
            AppEvent::OpenChannel { channel_id } => {
                self.active_channel = channel_id;
                true
            }
            _ => false,
        }
    }
}

```

---

### 3.2. Паттерн Сетевого Моста Tokio ↔ Шина без поллинга

Сетевая задача не использует `sleep()`, а ждет поступления сообщений на `async`-селекторах:

```rust
pub struct ChatStreamBridge {
    reader: ChatReader,
    writer: ChatWriter,
    bus_tx: PublisherSender<AppEvent>,
    cmd_rx: tokio::sync::mpsc::UnboundedReceiver<Envelope<ChatCommand>>,
    egui_ctx: egui::Context,
}

impl ChatStreamBridge {
    pub async fn run(mut self) {
        let mut reader = self.reader;
        let mut writer = self.writer;
        let bus_tx = self.bus_tx;
        let mut cmd_rx = self.cmd_rx;
        let ctx = self.egui_ctx;

        // Задача 1: QUIC -> lib_bus
        let read_task = tokio::spawn(async move {
            while let Ok(Some(msg)) = reader.receive_message::<ChatEvent>().await {
                let event = chat_event_to_app_event(msg.envelope.payload);
                if bus_tx.publish(event).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });

        // Задача 2: UI команды -> QUIC (пассивно спит в recv)
        let write_task = tokio::spawn(async move {
            while let Some(envelope) = cmd_rx.recv().await {
                if let Err(e) = writer.send_message(&envelope).await {
                    tracing::warn!("QUIC send error: {e}");
                    break;
                }
            }
        });

        let _ = tokio::join!(read_task, write_task);
    }
}

```

---

### 3.3. Паттерн UI (`VoxyApp` + `egui_dock` + Dnd)

```rust
use eframe::egui;
use egui_dock::{DockArea, DockState, TabViewer};
use std::sync::Arc;
use std::collections::BTreeMap;
use lib_protocol::identifiers::{ChannelId, MessageId};

pub struct VoxyApp {
    // Реактивное состояние темы
    theme_reader: StateReader<ThemeTokens>,
    last_theme_id: Option<ThemeId>,

    // Читатель истории сообщений активного канала
    chat_snapshot: tokio::sync::watch::Receiver<Arc<BTreeMap<MessageId, Arc<Message>>>>,

    // Локальное UI-состояние
    dock: DockState<Tab>,
    pending_events: Vec<AppEvent>,
    bus_tx: PublisherSender<AppEvent>,
    bus_rx: crossfire::Rx<AppEvent>,
}

impl eframe::App for VoxyApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 1. Применяем тему, если изменилась (проверка атомарного ID ~10 нс)
        let theme = self.theme_reader.get_arc();
        if self.last_theme_id != Some(theme.id) {
            ctx.set_visuals(theme.to_egui_visuals());
            self.last_theme_id = Some(theme.id);
        }

        // 2. Дренируем системные события для UI
        while let Ok(event) = self.bus_rx.try_recv() {
            match event {
                AppEvent::VoiceActivity { user_id, is_speaking } => {
                    // Обновляем локальное состояние активности спикеров
                }
                _ => {}
            }
        }

        // 3. Отправляем накопленные за предыдущий кадр действия в шину
        for event in self.pending_events.drain(..) {
            let _ = self.bus_tx.publish(event);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let theme = self.theme_reader.get_arc();
        let history = self.chat_snapshot.borrow().clone();

        egui::CentralPanel::default().show_inside(ui, |ui| {
            let mut viewer = VoxyTabViewer {
                theme: &theme,
                history: &history,
                pending_events: &mut self.pending_events,
            };

            DockArea::new(&mut self.dock)
                .style(theme.to_dock_style())
                .show_inside(ui, &mut viewer);
        });

        // Обработка нативного Drag-and-Drop превью
        if let Some(card_id) = egui::DragAndDrop::payload::<u64>(ui.ctx()) {
            if let Some(pos) = ui.ctx().pointer_interact_pos() {
                egui::show_tooltip_at_pointer(ui.ctx(), egui::Id::new("dnd_tooltip"), |ui| {
                    ui.label(format!("Перемещение карточки #{card_id}"));
                });
            }
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.theme_reader.get_arc().bg_root.to_normalized_gamma_f32()
    }
}

```

---

## 4. Памятка при разработке новых фичей

1. **Хотите добавить экран/вкладку?**

- Добавьте вариант в `enum Tab`.
- Опишите рендер в `VoxyTabViewer::ui`.
- Не трогайте сетевой код и шину.

2. **Нужно передать действие из UI в бэкенд?**

- Добавьте вариант в `AppEvent`.
- В UI вызовите `self.pending_events.push(AppEvent::...)`.

3. **Нужно хранить и показывать новую коллекцию?**

- Создайте структуру актора с реализацией `HandlerSync`.
- Запустите её в отдельном `std::thread`.
- Для UI отдавайте снапшоты через `watch::Sender<Arc<T>>`.
