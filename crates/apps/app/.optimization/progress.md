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
