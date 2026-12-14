use std::cell::RefCell;
use std::rc::Rc;

use rustc_hash::FxHashMap;
use voxy_common::str::{shared, SharedStr};
use voxy_dock::{
    AcceptRule, Caps, Component, ComponentBehavior, ComponentCx, ComponentId, ComponentRef,
    ComponentRegistry, ComponentType, DockEvent, DockOp, DragPayload, DropPolicy, Embeddable,
    EmptyBehavior, Hint, OnReject, Outbox, Presentation, SlotKind, SlotName, SlotSpec, Target,
    Tone,
};

use crate::media::MediaController;
use crate::voxy_ui::app::{AppState, DockRenderer};
use crate::voxy_ui::screens::chat_screen::{
    show_chats_screen, show_single_chat_thread_screen, ChatDockAdapter, ChatSlot, ChatsScreenState,
};
use crate::voxy_ui::screens::{
    show_group_profile_screen, show_notifications_screen, show_profile_screen,
};
use crate::voxy_ui::AppScreen;
use crate::voxy_ui::DataManager;

pub const COMP_CHATS: ComponentType = ComponentType("chats");
pub const COMP_THREAD: ComponentType = ComponentType("chat_thread");
pub const COMP_NOTIFICATIONS: ComponentType = ComponentType("notifications");
pub const COMP_PROFILE: ComponentType = ComponentType("profile");
pub const COMP_GROUP_PROFILE: ComponentType = ComponentType("group_profile");
pub const COMP_VOICE: ComponentType = ComponentType("voice");
pub const COMP_CAMERA: ComponentType = ComponentType("camera");
pub const COMP_SCREEN: ComponentType = ComponentType("screen");
pub const COMP_UI_KIT: ComponentType = ComponentType("ui_kit");
pub const COMP_PLAYER: ComponentType = ComponentType("player");

pub const SLOT_DOCK: SlotName = SlotName("dock");
/// Открытый чат справа от списка в `Chats`.
pub const SLOT_CHAT: SlotName = SlotName("chat");
pub const SLOT_SIDE: SlotName = SlotName("side");
pub const SLOT_PARTICIPANTS: SlotName = SlotName("participants");

pub struct AppEnvState<'a> {
    pub app: &'a mut AppState,
    pub media: &'a mut MediaController,
}

pub type AppRegistry = ComponentRegistry<AppEnvState<'static>>;

pub fn ref_from_screen(screen: &AppScreen) -> ComponentRef {
    match screen {
        AppScreen::Login
        | AppScreen::TwoFactor
        | AppScreen::Register
        | AppScreen::Loading
        | AppScreen::Chats
        | AppScreen::Servers
        | AppScreen::Search => ComponentRef::new(COMP_CHATS, 0),
        AppScreen::ChatThread(id) => ComponentRef::new(COMP_THREAD, *id),
        AppScreen::Notifications => ComponentRef::new(COMP_NOTIFICATIONS, 0),
        AppScreen::Profile => ComponentRef::new(COMP_PROFILE, 0),
        AppScreen::GroupProfile(id) => ComponentRef::new(COMP_GROUP_PROFILE, *id),
        AppScreen::Voice => ComponentRef::new(COMP_VOICE, 0),
        #[cfg(not(target_arch = "wasm32"))]
        AppScreen::Camera => ComponentRef::new(COMP_CAMERA, 0),
        #[cfg(target_os = "linux")]
        AppScreen::Screen => ComponentRef::new(COMP_SCREEN, 0),
        AppScreen::UiKit => ComponentRef::new(COMP_UI_KIT, 0),
    }
}

pub struct ChatsBehavior;
static CHATS_SLOTS: [SlotSpec; 2] = [
    SlotSpec {
        name: SLOT_DOCK,
        kind: SlotKind::Embed {
            min_size: egui::vec2(160.0, 90.0),
            empty: EmptyBehavior::Placeholder("Перетащите сюда плеер или профиль"),
        },
        accepts: AcceptRule::Types(&[COMP_PLAYER, COMP_PROFILE]),
        policy: DropPolicy::Embed,
        on_reject: OnReject::FallThrough,
        max_children: None,
        hint: |_| Hint::allowed("Встроить в список чатов"),
    },
    SlotSpec {
        name: SLOT_CHAT,
        kind: SlotKind::Embed {
            min_size: egui::vec2(240.0, 200.0),
            empty: EmptyBehavior::Placeholder("Выберите чат"),
        },
        accepts: AcceptRule::Types(&[COMP_THREAD]),
        // Полный слот не отказывает: прежний чат уходит вкладкой в root.
        policy: DropPolicy::Replace,
        on_reject: OnReject::FallThrough,
        max_children: Some(1),
        hint: |_| Hint::allowed("Открыть чат здесь"),
    },
];

/// Чат, который сейчас лежит во встроенном слоте `Chats`: (id компонента, id чата).
fn chat_slot_occupant(
    cx: &ComponentCx<'_, '_, AppEnvState<'_>>,
    host_id: ComponentId,
) -> Option<(ComponentId, u64)> {
    let space = cx.env.world.embed_space(host_id, SLOT_CHAT)?;
    cx.env
        .world
        .tree(space)?
        .components()
        .into_iter()
        .find(|c| c.r#ref.ty == COMP_THREAD)
        .map(|c| (c.id, c.r#ref.arg))
}

/// Тащат ли сейчас компонент, который слот `slot` этого хозяина может принять. Слот-приёмник
/// показывается только под такой drag, а не под любой (в том числе под сам хозяин).
fn drag_fits_slot(cx: &ComponentCx<'_, '_, AppEnvState<'_>>, slot: SlotName) -> bool {
    let world = &cx.env.world;
    let Some(DragPayload::Component(id)) = world.drag_session().map(|s| &s.payload) else {
        return false;
    };
    let Some(dragged) = world.component(*id) else {
        return false;
    };
    dragged.id != cx.host.id
        && world
            .check_embed(dragged.r#ref, Some(dragged.id), &cx.host, slot)
            .is_ok()
}

/// Что `Chats` делает со слотом открытого чата в этом кадре.
#[derive(Debug, PartialEq, Eq)]
enum ChatSlotStep {
    /// Ничего: выбор и жилец слота совпадают.
    Idle,
    /// Слот изменил док (drop, вынос, замена, закрытие): выбор следует за жильцом.
    FollowDock(Option<u64>),
    /// Выбор изменили в приложении (список, упоминание): привести слот к нему.
    Apply { close_old: bool, open: Option<u64> },
}

/// `seen` — жилец слота в прошлый кадр, `occupant` — сейчас, `wanted` — выбранный чат.
///
/// Изменение со стороны дока — источник истины, иначе вынос чата из слота тут же вернул бы
/// его обратно по ещё не сброшенному выбору.
fn plan_chat_slot(seen: Option<u64>, occupant: Option<u64>, wanted: Option<u64>) -> ChatSlotStep {
    if occupant != seen {
        return ChatSlotStep::FollowDock(occupant);
    }
    if wanted == occupant {
        return ChatSlotStep::Idle;
    }
    ChatSlotStep::Apply {
        close_old: occupant.is_some(),
        open: wanted,
    }
}

/// Держит выбранный в списке чат и жильца слота согласованными (см. [`plan_chat_slot`]).
fn sync_chat_slot(cx: &mut ComponentCx<'_, '_, AppEnvState<'_>>, host_id: ComponentId) {
    let occupant = chat_slot_occupant(cx, host_id);
    let chats = &mut cx.state().app.chats;
    let step = plan_chat_slot(
        chats.chat_slot_seen,
        occupant.map(|(_, chat)| chat),
        chats.main_chats_selected_id,
    );
    match step {
        ChatSlotStep::Idle => {}
        ChatSlotStep::FollowDock(chat) => {
            chats.chat_slot_seen = chat;
            chats.main_chats_selected_id = chat;
        }
        ChatSlotStep::Apply { close_old, open } => {
            if let (true, Some((id, _))) = (close_old, occupant) {
                cx.defer(DockOp::Close {
                    what: Target::Id(id),
                });
            }
            if let Some(chat) = open {
                cx.defer(DockOp::Embed {
                    host: Target::Id(host_id),
                    slot: SLOT_CHAT,
                    comp: ComponentRef::new(COMP_THREAD, chat),
                    name: None,
                });
            }
        }
    }
}

impl ComponentBehavior<AppEnvState<'_>> for ChatsBehavior {
    fn ty(&self) -> ComponentType {
        COMP_CHATS
    }
    fn caps(&self) -> Caps {
        Caps {
            draggable: true,
            closable: false,
            singleton: true,
            embeddable: Embeddable::No,
            slots: &CHATS_SLOTS,
            header: voxy_dock::HeaderMode::Custom,
        }
    }
    fn title(&self, _c: &Component, _state: &AppEnvState<'_>) -> SharedStr {
        SharedStr::from_static("Чаты")
    }
    fn ui(
        &self,
        ui: &mut egui::Ui,
        c: &mut Component,
        cx: &mut ComponentCx<'_, '_, AppEnvState<'_>>,
    ) {
        let host_id = cx.host.id;
        sync_chat_slot(cx, host_id);
        let has_embedded = cx
            .env
            .world
            .embed_space(host_id, SLOT_DOCK)
            .and_then(|space| cx.env.world.tree(space))
            .is_some_and(|tree| !tree.is_empty());
        let slot_height = if has_embedded {
            172.0
        } else if drag_fits_slot(cx, SLOT_DOCK) {
            68.0
        } else {
            0.0
        };
        let mut render = |ui: &mut egui::Ui,
                          slot: Option<(ChatSlot, egui::Rect)>,
                          region: &mut dyn FnMut(
            &mut egui::Ui,
            &mut ChatsScreenState,
            &mut DataManager,
        )| {
            if let Some((target, rect)) = slot.filter(|(_, rect)| rect.is_positive()) {
                let (slot_name, salt) = match target {
                    ChatSlot::List => (SLOT_DOCK, "chats_slot_box"),
                    ChatSlot::Dialog => (SLOT_CHAT, "chats_dialog_slot_box"),
                };
                let mut slot_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt((salt, host_id))
                        .max_rect(rect)
                        .layout(egui::Layout::top_down(egui::Align::LEFT)),
                );
                slot_ui.set_clip_rect(rect);
                cx.embed(&mut slot_ui, slot_name);
            }
            let app = &mut cx.env.state.app;
            region(ui, &mut app.chats, &mut app.data);
        };
        show_chats_screen(
            ui,
            &mut ChatDockAdapter::new(host_id.as_u32(), slot_height, &mut render),
        );
        let chats = &mut cx.state().app.chats;
        let handle = chats.list_header_handle.take();
        // Шапка диалога сервера и широкого режима без списка тянет не Chats, а чат в слоте.
        chats.dialog_header_handle = None;
        if let Some(handle) = handle {
            cx.drag_handle(&handle);
        }
        DockRenderer::collect_chat_events(cx.state().app);
    }
}

#[derive(Default)]
pub struct ThreadBehavior {
    title_cache: RefCell<FxHashMap<u64, SharedStr>>,
    /// Треды с вложенными в боковой слот компонентами (плеер и т. п.): у вложенного своя жизнь
    /// (прогресс, анимации), поэтому кадр такого треда кэшировать нельзя. Ставит `ui`.
    busy: RefCell<rustc_hash::FxHashSet<ComponentId>>,
}

/// Ревизия вида треда для кэша панелей. `None` — пока в треде что-то живое (набор текста,
/// голосовое, загрузка файла, идущая подгрузка истории): такой кадр не кэшируется.
///
/// Любое изменение данных, от которых зависит вид, должно менять значение: иначе панель, до
/// которой не дотягивается указатель, покажет устаревшее. Режим `Shadow` ловит такие промахи.
fn thread_rev(app: &AppState, chat_id: u64) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let (chats, data) = (&app.chats, &app.data);
    if chats.playing_voice_msg_id.is_some()
        || chats.attach_menu_open
        || data.message_history_pending()
    {
        return None;
    }
    let store = data.chat_store_ref();
    let chat = store.chats.iter().find(|c| c.id == chat_id)?;
    let ui = data.ui_store_ref();
    if chat.typing_until.is_some() || !ui.upload_queue.is_empty() || ui.file_preview.is_some() {
        return None;
    }
    let call = &data.call_store_ref().call;

    let mut h = rustc_hash::FxHasher::default();
    chat_id.hash(&mut h);
    data.message_data_rev().hash(&mut h);
    (&chat.title, chat.online, chat.is_group, chat.members.len(), &chat.description).hash(&mut h);
    store.chat_drafts.get(&chat_id).hash(&mut h);
    store.chat_staged_files.get(&chat_id).hash(&mut h);
    (&chats.draft_message, &chats.staged_files, chats.attach_menu_chat_id).hash(&mut h);
    (call.active, call.chat_id, call.is_server_call).hash(&mut h);
    (
        ui.local_search_chat_id,
        &ui.local_search_query,
        ui.local_file_chat_id,
        ui.green_outline_chat_id,
        ui.group_profile_overlay_chat_id,
    )
        .hash(&mut h);
    Some(h.finish())
}
static THREAD_SLOTS: [SlotSpec; 1] = [SlotSpec {
    name: SLOT_SIDE,
    kind: SlotKind::Embed {
        min_size: egui::vec2(160.0, 90.0),
        empty: EmptyBehavior::Collapse,
    },
    accepts: AcceptRule::Types(&[COMP_PLAYER]),
    policy: DropPolicy::Embed,
    on_reject: OnReject::FallThrough,
    max_children: Some(2),
    hint: |_| Hint::allowed("Встроить плеер в чат"),
}];

impl ComponentBehavior<AppEnvState<'_>> for ThreadBehavior {
    fn ty(&self) -> ComponentType {
        COMP_THREAD
    }
    fn caps(&self) -> Caps {
        Caps {
            draggable: true,
            closable: true,
            singleton: false,
            // Встраивается в слот открытого чата `Chats`; вкладкой/панелью живёт и без него.
            embeddable: Embeddable::OnlyIn(&[COMP_CHATS]),
            slots: &THREAD_SLOTS,
            header: voxy_dock::HeaderMode::Custom,
        }
    }
    fn title(&self, c: &Component, _state: &AppEnvState<'_>) -> SharedStr {
        self.title_cache
            .borrow_mut()
            .entry(c.r#ref.arg)
            .or_insert_with(|| shared::format!("Чат #{}", c.r#ref.arg))
            .clone()
    }
    fn dirty_rev(&self, c: &Component, state: &AppEnvState<'_>) -> Option<u64> {
        if self.busy.borrow().contains(&c.id) {
            return None;
        }
        thread_rev(&*state.app, c.r#ref.arg)
    }
    fn on_replayed(&self, c: &Component, state: &mut AppEnvState<'_>) {
        // Воспроизведённая панель не зовёт `begin_message_view`: без отметки её виды ленты
        // выгрузились бы как неиспользуемые, а с ними — позиция прокрутки и высоты.
        state
            .app
            .data
            .keep_message_views_alive(crate::voxy_ui::ConvKey::Chat(c.r#ref.arg));
    }
    fn ui(
        &self,
        ui: &mut egui::Ui,
        c: &mut Component,
        cx: &mut ComponentCx<'_, '_, AppEnvState<'_>>,
    ) {
        let host_id = cx.host().id;

        let has_embedded = cx
            .env
            .world
            .embed_space(host_id, SLOT_SIDE)
            .and_then(|sp| cx.env.world.tree(sp))
            .is_some_and(|t| !t.is_empty());
        {
            let mut busy = self.busy.borrow_mut();
            if has_embedded {
                busy.insert(host_id);
            } else {
                busy.remove(&host_id);
            }
        }
        if has_embedded || drag_fits_slot(cx, SLOT_SIDE) {
            egui::Panel::bottom(egui::Id::new(("thread_side_slot", host_id)))
                .resizable(true)
                .default_size(120.0)
                .min_size(36.0)
                .show(ui, |ui| {
                    cx.embed(ui, SLOT_SIDE);
                });
        }

        let flat = cx.presentation != Presentation::Embedded;
        let app = &mut cx.state().app;
        app.chats.dialog_flat = flat;
        show_single_chat_thread_screen(ui, &mut app.chats, &mut app.data, c.r#ref.arg);
        let handle = app.chats.dialog_header_handle.take();
        app.chats.dialog_flat = false;
        DockRenderer::collect_chat_events(app);
        if let Some(handle) = handle {
            // Шапка чата тянет весь чат: во встроенном слоте это «вынести из Chats».
            cx.drag_handle(&handle);
        }
    }
}

pub struct VoiceBehavior;
static VOICE_SLOTS: [SlotSpec; 1] = [SlotSpec {
    name: SLOT_PARTICIPANTS,
    kind: SlotKind::DropArea,
    accepts: AcceptRule::Payload(|p| matches!(p, DragPayload::User(_))),
    policy: DropPolicy::Notify,
    on_reject: OnReject::FallThrough,
    max_children: None,
    hint: |cx| match cx.payload {
        DragPayload::User(uid) => {
            Hint::new(shared::format!("Пригласить #{uid} в звонок"), Tone::Allowed)
        }
        _ => Hint::allowed("Пригласить в звонок"),
    },
}];

impl ComponentBehavior<AppEnvState<'_>> for VoiceBehavior {
    fn ty(&self) -> ComponentType {
        COMP_VOICE
    }
    fn caps(&self) -> Caps {
        Caps {
            draggable: true,
            closable: true,
            singleton: true,
            embeddable: Embeddable::No,
            slots: &VOICE_SLOTS,
            header: voxy_dock::HeaderMode::Dock,
        }
    }
    fn title(&self, _c: &Component, _state: &AppEnvState<'_>) -> SharedStr {
        SharedStr::from_static("Голос / Звонок")
    }
    fn ui(
        &self,
        ui: &mut egui::Ui,
        _c: &mut Component,
        cx: &mut ComponentCx<'_, '_, AppEnvState<'_>>,
    ) {
        let rect = ui.available_rect_before_wrap();
        cx.drop_area(ui, SLOT_PARTICIPANTS, rect);

        let env_state = cx.state();
        env_state.app.voice.ui(
            ui,
            env_state.media,
            &mut env_state.app.data,
            #[cfg(not(target_arch = "wasm32"))]
            &mut env_state.app.camera,
        );
        if let Some(act) = env_state.app.voice.pending_nav.take() {
            env_state.app.pending_nav = Some(act);
        }
    }
    fn on_dock_event(
        &self,
        _c: &Component,
        ev: &DockEvent,
        _state: &mut AppEnvState<'_>,
        out: &mut dyn Outbox,
    ) {
        if let DockEvent::DroppedOnSlot {
            payload: DragPayload::User(_),
            ..
        } = ev
        {
            out.push_event(*ev);
        }
    }
}

pub struct PlayerBehavior;
impl ComponentBehavior<AppEnvState<'_>> for PlayerBehavior {
    fn ty(&self) -> ComponentType {
        COMP_PLAYER
    }
    fn caps(&self) -> Caps {
        Caps {
            draggable: true,
            closable: true,
            singleton: false,
            embeddable: Embeddable::OnlyIn(&[COMP_CHATS, COMP_THREAD]),
            slots: &[],
            header: voxy_dock::HeaderMode::Dock,
        }
    }
    fn title(&self, _c: &Component, _state: &AppEnvState<'_>) -> SharedStr {
        SharedStr::from_static("Плеер")
    }
    fn ui(
        &self,
        ui: &mut egui::Ui,
        _c: &mut Component,
        cx: &mut ComponentCx<'_, '_, AppEnvState<'_>>,
    ) {
        crate::voxy_ui::components::show_player_ui(ui, &mut cx.env.state.app.player);
    }
}

pub struct NotificationsBehavior;
impl ComponentBehavior<AppEnvState<'_>> for NotificationsBehavior {
    fn ty(&self) -> ComponentType {
        COMP_NOTIFICATIONS
    }
    fn caps(&self) -> Caps {
        Caps {
            singleton: true,
            ..Caps::default()
        }
    }
    fn title(&self, _c: &Component, _state: &AppEnvState<'_>) -> SharedStr {
        SharedStr::from_static("Уведомления")
    }
    fn ui(
        &self,
        ui: &mut egui::Ui,
        _c: &mut Component,
        cx: &mut ComponentCx<'_, '_, AppEnvState<'_>>,
    ) {
        if let Some(act) = show_notifications_screen(ui, &mut cx.env.state.app.data) {
            cx.env.state.app.pending_nav = Some(act);
        }
    }
}

pub struct ProfileBehavior;
impl ComponentBehavior<AppEnvState<'_>> for ProfileBehavior {
    fn ty(&self) -> ComponentType {
        COMP_PROFILE
    }
    fn caps(&self) -> Caps {
        Caps {
            singleton: true,
            embeddable: Embeddable::OnlyIn(&[COMP_CHATS]),
            ..Caps::default()
        }
    }
    fn title(&self, _c: &Component, _state: &AppEnvState<'_>) -> SharedStr {
        SharedStr::from_static("Профиль")
    }
    fn ui(
        &self,
        ui: &mut egui::Ui,
        _c: &mut Component,
        cx: &mut ComponentCx<'_, '_, AppEnvState<'_>>,
    ) {
        if let Some(act) = show_profile_screen(ui, &mut cx.env.state.app.data) {
            cx.env.state.app.pending_nav = Some(act);
        }
    }
}

#[derive(Default)]
pub struct GroupProfileBehavior {
    title_cache: RefCell<FxHashMap<u64, SharedStr>>,
}
impl ComponentBehavior<AppEnvState<'_>> for GroupProfileBehavior {
    fn ty(&self) -> ComponentType {
        COMP_GROUP_PROFILE
    }
    fn caps(&self) -> Caps {
        Caps::default()
    }
    fn title(&self, c: &Component, _state: &AppEnvState<'_>) -> SharedStr {
        self.title_cache
            .borrow_mut()
            .entry(c.r#ref.arg)
            .or_insert_with(|| shared::format!("Группа #{}", c.r#ref.arg))
            .clone()
    }
    fn ui(
        &self,
        ui: &mut egui::Ui,
        c: &mut Component,
        cx: &mut ComponentCx<'_, '_, AppEnvState<'_>>,
    ) {
        if let Some(act) = show_group_profile_screen(ui, &mut cx.env.state.app.data, c.r#ref.arg) {
            cx.env.state.app.pending_nav = Some(act);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub struct CameraBehavior;
#[cfg(not(target_arch = "wasm32"))]
impl ComponentBehavior<AppEnvState<'_>> for CameraBehavior {
    fn ty(&self) -> ComponentType {
        COMP_CAMERA
    }
    fn caps(&self) -> Caps {
        Caps {
            singleton: true,
            ..Caps::default()
        }
    }
    fn title(&self, _c: &Component, _state: &AppEnvState<'_>) -> SharedStr {
        SharedStr::from_static("Камера")
    }
    fn ui(
        &self,
        ui: &mut egui::Ui,
        _c: &mut Component,
        cx: &mut ComponentCx<'_, '_, AppEnvState<'_>>,
    ) {
        let s = &mut cx.env.state;
        s.app.camera.ui(ui, s.media);
    }
}

#[cfg(target_os = "linux")]
pub struct ScreenBehavior;
#[cfg(target_os = "linux")]
impl ComponentBehavior<AppEnvState<'_>> for ScreenBehavior {
    fn ty(&self) -> ComponentType {
        COMP_SCREEN
    }
    fn caps(&self) -> Caps {
        Caps {
            singleton: true,
            ..Caps::default()
        }
    }
    fn title(&self, _c: &Component, _state: &AppEnvState<'_>) -> SharedStr {
        SharedStr::from_static("Экран")
    }
    fn ui(
        &self,
        ui: &mut egui::Ui,
        _c: &mut Component,
        cx: &mut ComponentCx<'_, '_, AppEnvState<'_>>,
    ) {
        let s = &mut cx.env.state;
        s.app.screen.ui(ui, s.media);
    }
}

pub struct UiKitBehavior;
impl ComponentBehavior<AppEnvState<'_>> for UiKitBehavior {
    fn ty(&self) -> ComponentType {
        COMP_UI_KIT
    }
    fn caps(&self) -> Caps {
        Caps {
            singleton: true,
            ..Caps::default()
        }
    }
    fn title(&self, _c: &Component, _state: &AppEnvState<'_>) -> SharedStr {
        SharedStr::from_static("Гайдлайн")
    }
    fn ui(
        &self,
        ui: &mut egui::Ui,
        _c: &mut Component,
        cx: &mut ComponentCx<'_, '_, AppEnvState<'_>>,
    ) {
        cx.state().app.ui_kit.ui(ui);
    }
}

pub fn build_registry<'a>() -> ComponentRegistry<AppEnvState<'a>> {
    let mut reg = ComponentRegistry::default();
    reg.register(Rc::new(ChatsBehavior));
    reg.register(Rc::new(ThreadBehavior::default()));
    reg.register(Rc::new(VoiceBehavior));
    reg.register(Rc::new(PlayerBehavior));
    reg.register(Rc::new(NotificationsBehavior));
    reg.register(Rc::new(ProfileBehavior));
    reg.register(Rc::new(GroupProfileBehavior::default()));
    #[cfg(not(target_arch = "wasm32"))]
    reg.register(Rc::new(CameraBehavior));
    #[cfg(target_os = "linux")]
    reg.register(Rc::new(ScreenBehavior));
    reg.register(Rc::new(UiKitBehavior));
    reg
}

#[cfg(test)]
mod chat_slot_tests {
    use super::{plan_chat_slot, ChatSlotStep};

    #[test]
    fn nothing_selected_and_empty_slot_is_idle() {
        assert_eq!(plan_chat_slot(None, None, None), ChatSlotStep::Idle);
    }

    #[test]
    fn selecting_a_chat_in_the_list_opens_it_in_the_slot() {
        assert_eq!(
            plan_chat_slot(None, None, Some(7)),
            ChatSlotStep::Apply {
                close_old: false,
                open: Some(7)
            }
        );
    }

    #[test]
    fn selecting_another_chat_closes_the_old_one_first() {
        assert_eq!(
            plan_chat_slot(Some(7), Some(7), Some(8)),
            ChatSlotStep::Apply {
                close_old: true,
                open: Some(8)
            }
        );
    }

    #[test]
    fn clearing_the_selection_only_closes_the_occupant() {
        assert_eq!(
            plan_chat_slot(Some(7), Some(7), None),
            ChatSlotStep::Apply {
                close_old: true,
                open: None
            }
        );
    }

    #[test]
    fn detaching_the_chat_clears_the_selection_instead_of_reopening_it() {
        // Чат вынесли из слота: жилец пропал, а выбор ещё указывает на него.
        assert_eq!(
            plan_chat_slot(Some(7), None, Some(7)),
            ChatSlotStep::FollowDock(None)
        );
    }

    #[test]
    fn a_chat_dropped_onto_the_slot_becomes_the_selection() {
        assert_eq!(
            plan_chat_slot(Some(7), Some(9), Some(7)),
            ChatSlotStep::FollowDock(Some(9))
        );
    }

    #[test]
    fn once_the_slot_follows_the_dock_the_next_frame_is_idle() {
        assert_eq!(plan_chat_slot(Some(9), Some(9), Some(9)), ChatSlotStep::Idle);
    }
}
