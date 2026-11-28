# О проекте: Встраивание компонентов и навигация (VoxyApp)

## Архитектура: собственная dock-система (замена egui_dock)

Проект отказался от `egui_dock` 0.21. Собственная рекурсивная dock-система
в `voxy_ui::dock::dock2` + рендер в `dock::render`.

### Ключевые файлы

| Файл                  | Назначение                                                                           |
| --------------------- | ------------------------------------------------------------------------------------ |
| `dock2/mod.rs`        | Re-export типов                                                                      |
| `dock2/node.rs`       | `Component`, `ComponentKind`, `DisplayMode`, `SurfaceKey`                            |
| `dock2/tree.rs`       | `DockTree`, `Node::{Leaf,Split,Stack}`, `insert_near`, `find_by_id`, `first_leaf`    |
| `dock2/area.rs`       | `DockArea` — рекурсивный рендер, `DockCallbacks`, drag-to-edge ghost, drop           |
| `dock2/drag.rs`       | `DragState`                                                                          |
| `dock/render.rs`      | `VoxyApp`, `AppState`, `DockRenderer` (реальные экраны), callback-и, post-apply drop |
| `dock/tab_manager.rs` | `TabManager` (события, контексты)                                                    |
| `data_manager.rs`     | `ScreenNavAction`                                                                    |

### Как работает вложенность (неограниченная)

```
Node = Leaf { component: Component, ratio: f32 }
     | Split { horizontal: bool, children: Vec<Node>, ratios: Vec<f32> }
     | Stack { children: Vec<Component>, active: usize, ratio: f32 }
```

`DockArea::show_inside` рекурсивно обходит дерево. Split рендерит детей через
`render_node` — Split внутри Stack внутри Split работает без ограничений.

### Два режима: Page vs Embedded (`Component.display: DisplayMode`)

- **Page** — вкладка в Stack: таб-бар 24px, заголовок, drag-зона. Клик переключает.
- **Embedded** — inline блок без таб-бара, тонкая шапка 20px за которую перетаскиваем.
  Создание: `Component::page(kind)` / `Component::embedded(kind)`.

### Drag-to-split (без кнопки ⊞) + встраивание в дерево

Перетаскивание **за саму вкладку / шапку** (`Sense::drag()`):

- При наведении на край 30px любого контейнера → ghost-подсветка (синий rect +
  индикатор края `→|` / `|←` / `↓` / `↑` / `⊞`) рисуется поверх дерева в `show_inside`.
- Отпускание → `on_drop(dragged: &Component, target: &Component, edge: DropEdge)`.
  `VoxyApp::ui` собирает в `RefCell<Vec<(Component, TabId, DropEdge)>>`; после
  `show_inside` применяет через `dock.move_near(target_id, dragged, edge)`.

**`move_near` (реальный move, не copy):**

1. `main.remove_by_id(dragged.id)` — удалить из старого места (как egui_dock).
2. `main.insert_near(target_id, dragged, edge)` — рекурсивный поиск цели:
   - **Leaf** (цель — лист): `Center` → Stack [existing, dragged];
     `Left/Top` → Split [dragged, existing]; `Right/Bottom` → Split [existing, dragged].
   - **Split** → рекурсия в детей; ребёнок вернул `Some(repl)` → замена.
   - **Stack** (цель — активная вкладка внутри Stack):
     - `Center` → push dragged как вкладку (дедуп по kind), активировать.
     - **`Left/Right/Top/Bottom` → обернуть САМ Stack в Split** [dragged_leaf, Stack]
       (или [Stack, dragged_leaf]) — это и есть «перетащили к краю → открылась
       вторая панель рядом», как в egui_dock. Раньше non-Center edge на Stack
       игнорировался и всегда push-вкладка — баг «открывает как вкладку».

Возврат `Option<Node>` из `insert_near` (а не bool) — чтобы Stack мог заменить
себя на Split в родителе (Split-ветка заменяет ребёнка, root-ветка `DockTree::move_near`
заменяет `self.main`).

### Ghost-подсветка

`DockArea.ghost: Option<(Rect, DropEdge)>` — заполняется в `render_leaf` /
`render_split` / `render_stack` при hover+during-drag. Отрисовывается ПОСЛЕ
`render_tree` — поверх всего (полупрозрачный синий + граница + индикатор края).

### Ghost-подсветка

`DockArea.ghost: Option<(Rect, DropEdge)>`. Заполняется в `render_leaf` /
`render_split` / `render_stack` при hover+during-drag. Отрисовывается ПОСЛЕ
`render_tree` — поверх всего (полупрозрачный синий + граница + индикатор края).

### Вкладки переключаются

Клик по табу → `on_tab_click(idx)` → `RefCell<Option<usize>>` → после `show_inside`
`active` в `Node::Stack` обновляется (capped by `stack_len()`).

### Плеер — кликабельная имитация

`ComponentKind::MediaPlayer` рендерится через `DockRenderer::render_component_content`:
тёмная видео-область, кнопки ⏮⏯⏭ без действия, прогресс-бар 42%, надпись
"Перетащите меня в другой контейнер". Открытие Ctrl+P → `open_media_player` →
`dock.add_to_main(...)`.

### Исправлено: две вкладки «Чаты»

Причина: `add_to_main` при root `Leaf` превращал в `Stack [existing, new]` без
дедупликации. Логин → `OpenScreen(Chats)` → дубликат. Фикс: `add_to_main`
сначала `find_kind` по всему дереву — если уже есть, активирует, не добавляет.

### Callback-и (DockArea не знает про AppState)

`DockCallbacks { renderer: &mut dyn ComponentRenderer, on_tab_click: &dyn Fn(usize), on_drop: &dyn Fn(&Component,&Component,DropEdge) }`.
RefCell в `VoxyApp::ui` делает замыкания `Fn` (не `FnMut`) — иначе borrow checker
не даёт держать `&mut self.dock` + `&mut self.state` одновременно. После
`show_inside` отложенные мутации применяются к `self.dock`.

### Что осталось 🚧

1. **Drop вставка в конкретный Container узел** — `insert_near` работает для
   Leaf/Stack/Split рекурсивно (это и есть «встраивание» в дерево). Визуальный
   Container-компонент как отдельный drop-target с превращением в Split — частично.
2. **File/Video drop** — `TabEvent::FileDrop` заглушка (не UI-drag, а hovered files).
3. **Сериализация дерева** — не сохраняется при перезапуске.
4. **Page↔Embedded toggle в рантайме** — только через код при создании.
5. **Runtime тест** — только `cargo check`.

## Статус компиляции ✅

```
cargo check -p app — без ошибок
```

`egui_dock` удалён из Cargo.toml. Система `dock2` компилируется чисто.
