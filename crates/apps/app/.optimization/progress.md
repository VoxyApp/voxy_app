# Optimization Progress

## Baseline (before any changes)

```
логин: 75 FPS (1.9ms) | 15955/s (3073.7KB/s) | frame: 212 (41973B, peak 3686)
регистрация: 75 FPS (2.0ms) | 20204/s (3603.4KB/s) | frame: 269 (49227B, peak 3686)
тотп: 75 FPS (1.3ms) | 10487/s (1749.8KB/s) | frame: 140 (23957B, peak 3686)
главный (без чата): 75 FPS (2.7ms) | 23795/s (4486.3KB/s) | frame: 317 (61203B, peak 6920)
открытый чат: 16 FPS (46.7ms) | 66219/s (21551.1KB/s) | frame: 4121 (1374448B, peak 26305)
открыты 2 чата (split): 10 FPS (80.2ms) | 69224/s (17487.4KB/s) | frame: 7229 (1866961B, peak 30908)
открыты 2 чата (вкладки): 23 FPS (34.3ms) | 70894/s (18695.5KB/s) | frame: 3131 (845665B, peak 30908)
```

## deslop-please (before)

```
error[field-leak]: MediaController::camera_stream
error[shallow-module]: app::media (8 of 12)
error[shallow-module]: app::voxy_ui::data (12 of 17)
error[shallow-module]: app::voxy_ui::data_manager (37 of 60)
error[shallow-module]: app::voxy_ui::data_manager::store (21 of 28)
```

## Phase 0 — Инструментарий и калибровка

### Шаг 0.3 — Headless alloc test (baseline)

- **Статус:** ✅ Готово
- **Файл:** `src/headless_alloc_test.rs`
- **Запуск:** `cargo test --lib headless_screens_alloc_report -- --nocapture`
- **Что делает:** гоняет реальные `VoxyApp` кадры через `egui::Context::run_ui`
  по 8 сценариям (логин, регистрация, тотп, главный, открытый чат,
  2 чата split, 2 чата вкладки, 2 чата вертикальный split).
  5 кадров прогрев, 20 кадров замер на сценарий.
- **Отчёт:** FPS, ms/frame, allocs/s, KB/s, avg frame allocs, peak,
  top-3 scopes per screen.
- **Baseline результат (60 кадров, Chats tab):**
  ```
  === headless alloc report ===
  frames: 60
  total: 362 allocs, 2864 bytes
  avg:   6.0 allocs/frame, 48 B/frame
  peak:  8 allocs, 386 bytes
  frame: 8 (386B, peak 8)
  ```
- **Что измеряет:** `DockTree::find_kind` + `Component::label` +
  `DockTree::surface_mut` — горячий путь кадра.
- **SharedStr::Static clone:** 0 allocs ✅
- **SharedStr::Shared clone:** 0 allocs ✅

### Шаг 0.4 — Demo mode (`--demo-screens`)

- **Статус:** ✅ Готово
- **Файл:** `src/voxy_ui/app/mod.rs`
- **Что делает:** `--demo-screens` / `VOXY_DEMO_SCREENS` env — авто-прогон
  8 сценариев по ~3 сек (225 кадров @ 75 FPS) в реальном GUI.
  `BenchAllocState` собирает per-frame allocs, `end_frame` advances.
  HUD скрывается на время замера (`alloc_hud.set_visible(false)`).
- **Запуск:** `cargo run -- --demo-screens` (debug build).

### Шаг 0.1 — shared_str.rs

- **Статус:** ✅ Уже готово. `SharedStr` (Static/Shared), `StackStr<N>`,
  `Borrow<str>`, `From<String>`, конвертация в `egui::WidgetText`/`RichText`
  через `as_str()`.
- **Тесты:** `cargo test --lib shared_str` — 5 passed, 0 failed.

### Шаг 0.2 — alloc_scope! в ключевых точках

- **Статус:** ✅ Уже расставлены в `app::logic`, `app::ui` (top_menu),
  `dock::area::show_inside`, `app::render_component`, `app::process_nav`,
  `app::prefs_popup`, `app::cmd_palette`, `app::search_popup`,
  `app::media_overlay`, `app::floating_popup`, `video::texture_update`,
  `media::poll`.

### Шаг 0.5 — alloc module в test cfg

- **Статус:** ✅ Готово
- **Файл:** `src/lib.rs`
- **Что делает:** `#[cfg(any(debug_assertions, test))]` вместо
  `#[cfg(debug_assertions)]` — alloc module виден в test build,
  headless benchmark может использовать `thread_snapshot`.

## Phase 1 — Устранение кадровых аллокаций в dock и app

### Шаг 1.1 — Component и DockTree на SharedStr

- **Статус:** 🔲 Не начато
- **Что нужно:**
  - `ComponentKind::Container { title: String }` → `Container { title: SharedStr }`
  - `Component::label(&self) -> String` → возвращать `SharedStr` (или `&str` через as_str())
  - `DockTree::surfaces: FxHashMap<SharedStr, Node>` вместо `HashMap<String, Node>`
  - `DockTree::active_surface: Option<SharedStr>` вместо `Option<String>`
  - В `VoxyApp::ui`: убрать `let ctx = ui.ctx().clone()` (передавать ссылку)
  - `drop_requests: RefCell<Vec<...>>` → `RefCell<ArrayVec<...>>` или `Option` (макс 1 drop за кадр)

### Шаг 1.2 — UiStore ключи на SharedStr

- **Статус:** 🔲 Не начато
- **Что нужно:**
  - `UiStore::embedded_rects: FxHashMap<SharedStr, [f32; 4]>`
  - `UiStore::pane_contexts: FxHashMap<SharedStr, PaneContextState>`
  - `UiStore::active_surface_key: Option<SharedStr>`
  - `pane_context_mut(&str)` — проверка через `get_mut` по `&str`, создание `SharedStr` только при первой вставке
  - `register_embedded_surface` — аналогично

## Phase 2 — Доменные модели на SharedStr

- **Статус:** 🔲 Не начато

## Phase 3 — StackStr + Arc<Galley> кеш

- **Статус:** 🔲 Не начато

## Phase 4 — Медиа-пайплайн Zero-Alloc

- **Статус:** 🔲 Не начато

## Phase 5 — Регрессионные тесты

- **Статус:** 🔲 Не начато

## Хранение сообщений: этап 0–1 (замеры и ядро `message_store`)

Замеры: release, песочница на 1 vCPU, criterion `--warm-up-time 0.3 --measurement-time 1`
(`cargo bench -p app --bench message_store`; базовый замер `range_height` —
`cargo test -p app --release baseline_range_height -- --ignored --nocapture`).
Цифры сравнимы между собой, но не между машинами.

### Базовый замер «до»: `HeightCache::range_height(0, n)` (его считает каждая панель на каждом кадре)

| загружено n | нс на вызов |
| --- | --- |
| 100 | 125 |
| 1 000 | 2 491 |
| 5 000 | 13 052 |
| 20 000 | 59 503 |

Линейный рост подтверждён. В release это микросекунды; в debug-сборке (opt-level 0) цена выше на порядок.

### Прокрутка вверх: резидентные сообщения и время

«unbounded» — тот же новый `SegmentedMaster` с порогом выгрузки `usize::MAX / 4`: модель прежнего
«мастер только растёт» по памяти, но НЕ точный замер старого кода (старые `merge_remote`/`order_remote`
сюда не входят).

| страниц по 60 | в памяти bounded | в памяти unbounded | время bounded | время unbounded |
| --- | --- | --- | --- | --- |
| 50 | 171 | 3 060 | 1.7 мс | 5.1 мс |
| 200 | 531 | 12 060 | 6.7 мс | 90 мс |
| 800 | 531 | 48 060 | 32 мс | 1 546 мс |

Bounded всегда ≤ `max_messages + страница` (по умолчанию 600 + 60): пила «растёт до порога → режем до радиуса».

### Остальные сценарии

| сценарий | время |
| --- | --- |
| `ingest_before_page` при n = 120 / 600 / 3 000 / 15 000 | 14.6 мкс / 37.7 мкс / 164.7 мкс / 958.7 мкс |
| `evict` при n = 700 / 3 000 | 40 мкс / 156 мкс |
| `jump/around_and_evict` | 9.4 мкс |

`ingest` перестраивает сегмент целиком (O(n)); при ограниченном n это дёшево, точечная вставка —
этап 4 манифеста.

## Кэш текста сообщений (`GalleyCache`, `bubble.rs`)

`render_rich_message_text` берёт раскладку из `DataManager::message_galley` по `(MessageId, rev)`;
упоминания — секции одного `LayoutJob`, клик и подсветка по раскладке. `ChatMessageItem.rev` —
локальная ревизия (`#[serde(skip)]`), выдаётся `MessageViewStore` при каждой новой версии сообщения.

`cargo test -p app --lib --features alloc-profiling headless_screens_alloc_report -- --nocapture`
(debug-сборка, mock-данные: упоминаний в них почти нет, поэтому выигрыш — от самого кэша раскладки;
время кадра в этом замере шумное, сравнивать стоит аллокации).

| Сценарий | аллокаций на кадр до → после | байт на кадр до → после |
| --- | --- | --- |
| открытый чат | 2322 → 2028 (−12.7%) | 714 986 → 663 964 |
| 2 чата (split) | 4390 → 4140 (−5.7%) | 1 238 514 → 1 402 595 |
| 2 чата (вкладки) | 4324 → 3969 (−8.2%) | 1 100 915 → 1 091 260 |
| 2 чата (вертикальный split) | 10199 → 9041 (−11.4%) | 2 621 341 → 2 432 922 |

В split-сценарии байты выросли: кэш держит `Arc<Galley>` по ширинам обеих панелей (это память
кэша, а не аллокации кадра). Остальное в кадре чата — не текст сообщений; следующий шаг —
посмотреть `top_scopes` по лентe (замер лежит в отчёте, но по умолчанию не печатается).

## Сегментированное хранение подключено к `MessageViewStore`, `After` по всей цепочке

Мастер беседы — `SegmentedMaster`: сегменты с границами `Open/Closed`, выгрузка по якорям панелей и
хвосту (`StoreConfig`: порог 600, радиус 100, хвост 100), страницы `Before` и `After` (SQLite, fake-сервер,
рантайм, IndexedDB), запоздавшие страницы отбрасываются. Демо-история не выгружается.

Интеграционные тесты (`history_tests`, рантайм + SQLite + fake-сервер): прокрутка на 25 страниц вверх держит
память в пределах `max_messages + страница`, ревизии выгруженных забываются, возврат вниз догружается `After`
из L2 до хвоста, сегмент остаётся непрерывным.

`cargo bench -p app --bench message_store` (release, 1 vCPU, повторный замер на итоговом модуле):

| Страниц по 60 | в памяти bounded / unbounded | время bounded / unbounded |
| --- | --- | --- |
| 50 | 531 / 3 060 | 1.7 мс / 5.3 мс |
| 200 | 291 / 12 060 | 7.0 мс / 92 мс |
| 800 | 591 / 48 060 | 33 мс / 2.0 с |

`ingest_before_page` при n = 120 / 600 / 3 000 / 15 000: 20 мкс / 54 мкс / 197 мкс / 1.4 мс;
`evict` при n = 700 / 3 000: 37 мкс / 174 мкс; перескок `Around` + выгрузка: 15 мкс.
(«unbounded» — тот же модуль без выгрузки, а не точный замер прежнего `merge_remote`/`order_remote`.)

`headless_screens_alloc_report` (debug, mock-данные, аллокаций на кадр): открытый чат 2322 → 2003,
2 чата (split) 4390 → 4122, вкладки 4324 → 3987, вертикальный split 10199 → 8974.

## Кэш геометрии панелей dock (`panel_cache`)

`ComponentBehavior::dirty_rev` (по умолчанию `None` — не кэшировать), режимы `PanelCacheMode::{Off, Shadow, On}`,
воспроизведение возвращает и зоны попадания. Сброс при любой операции над деревом, закрытии компонента и
`invalidate_panel_cache()`. Ни один компонент приложения пока не заявляет ревизию: механизм неактивен, пока
компонент явно не подключится (рекомендуется сначала `Shadow`, он считает расхождения).

## Панель реакций, общий компонент попапа, кэш геометрии пузырей, отсечение невидимых сообщений

Замеры: `cargo test -p app --lib --features alloc-profiling headless_screens_alloc_report -- --nocapture`
(debug, mock-данные, аллокаций на кадр). База — ветка `refactor/deslop-modules` на коммите `8a9c827`.

| Сценарий | база | без полоски реакций в пузыре | + кэш пузырей и отсечение вне экрана |
| --- | --- | --- | --- |
| открытый чат | 2033 | 1722 | 744 |
| 2 чата (split) | 4064 | 3365 | 1122 |
| 2 чата (вкладки) | 3902 | 3134 | 639 |
| 2 чата (вертикальный split) | 8920 | 6971 | 3349 |

Что что даёт:
- **Полоска из пяти иконок реакций в каждом пузыре убрана** (−15…−22%): реакции выбираются в окне по ПКМ (мышь)
  или тапу (тач), окно рисуется один раз за кадр на уровне ленты.
- **Кэш пузырей один не помогает** (в замере 1786 против 1722): записываются только пузыри целиком в области
  просмотра, а лента раскладывала все загруженные. Поэтому кэш работает вместе с отсечением.
- **Отсечение невидимых сообщений** (запас 240 px, место резервируется по измеренной высоте): кадр ленты на 60
  сообщениях 987 → 119 аллокаций; видимая геометрия побайтно совпадает с полной раскладкой, в том числе после
  прокрутки (тесты `message_feed::tests`).
- Воспроизведённый пузырь: 18 аллокаций на 20 пузырей против 468 при полной перерисовке.

Не вошло в замер: интерактивные сценарии (движение курсора, прокрутка) в отчёте не снимаются.
