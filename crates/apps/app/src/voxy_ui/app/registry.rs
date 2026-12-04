use std::cell::RefCell;
use std::rc::Rc;

use rustc_hash::FxHashMap;
use voxy_common::str::{shared, SharedStr};
use voxy_dock::{
    AcceptRule, Caps, Component, ComponentBehavior, ComponentCx, ComponentRef, ComponentRegistry,
    ComponentType, DockEvent, DragPayload, DropPolicy, Embeddable, EmptyBehavior, Hint, OnReject,
    Outbox, SlotKind, SlotName, SlotSpec, Tone,
};

use crate::media::MediaController;
use crate::voxy_ui::app::{AppState, DockRenderer};
use crate::voxy_ui::screens::chat_screen::{
    show_chats_screen, show_single_chat_thread_screen, ChatDockAdapter, ChatsScreenState,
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
static CHATS_SLOTS: [SlotSpec; 1] = [SlotSpec {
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
}];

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
        let has_embedded = cx
            .env
            .world
            .embed_space(host_id, SLOT_DOCK)
            .and_then(|space| cx.env.world.tree(space))
            .is_some_and(|tree| !tree.is_empty());
        let slot_height = if has_embedded {
            172.0
        } else if cx.env.world.is_dragging() {
            68.0
        } else {
            0.0
        };
        let mut render = |ui: &mut egui::Ui,
                          slot: Option<egui::Rect>,
                          region: &mut dyn FnMut(
            &mut egui::Ui,
            &mut ChatsScreenState,
            &mut DataManager,
        )| {
            if let Some(rect) = slot.filter(|rect| rect.is_positive()) {
                let mut slot_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("chats_slot_box", host_id))
                        .max_rect(rect)
                        .layout(egui::Layout::top_down(egui::Align::LEFT)),
                );
                slot_ui.set_clip_rect(rect);
                cx.embed(&mut slot_ui, SLOT_DOCK);
            }
            let app = &mut cx.env.state.app;
            region(ui, &mut app.chats, &mut app.data);
        };
        show_chats_screen(
            ui,
            &mut ChatDockAdapter::new(host_id.as_u32(), slot_height, &mut render),
        );
        DockRenderer::collect_chat_events(cx.state().app);
    }
}

#[derive(Default)]
pub struct ThreadBehavior {
    title_cache: RefCell<FxHashMap<u64, SharedStr>>,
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
            embeddable: Embeddable::No,
            slots: &THREAD_SLOTS,
        }
    }
    fn title(&self, c: &Component, _state: &AppEnvState<'_>) -> SharedStr {
        self.title_cache
            .borrow_mut()
            .entry(c.r#ref.arg)
            .or_insert_with(|| shared::format!("Чат #{}", c.r#ref.arg))
            .clone()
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
        if has_embedded || cx.env.world.is_dragging() {
            egui::Panel::bottom(egui::Id::new(("thread_side_slot", host_id)))
                .resizable(true)
                .default_size(120.0)
                .min_size(36.0)
                .show(ui, |ui| {
                    cx.embed(ui, SLOT_SIDE);
                });
        }

        let app = &mut cx.state().app;
        show_single_chat_thread_screen(ui, &mut app.chats, &mut app.data, c.r#ref.arg);
        DockRenderer::collect_chat_events(app);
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
