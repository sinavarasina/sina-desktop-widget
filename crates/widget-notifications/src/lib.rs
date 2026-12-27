//! Modular Freedesktop desktop notifications widget: D-Bus daemon, left-bar pill + incoming
//! ticker, Notification Center overlay, atomic disk persistence, and XDG notification sounds.

mod bar;
mod center;
mod center_card;
mod center_header;
mod icons;
mod sound;
mod storage;
mod store;
mod ticker;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use sina_core::config::TomlDoc;
use sina_core::palette::PaletteRole;
use sina_core::settings::{
    QuickSettingTile, SettingControl, SettingEntry, SettingValue, SettingsSection,
};
use sina_core::sounds::SoundCue;
use sina_core::types::{BarHoverTarget, IpcAction, resolve_next, scroll_direction_y};
use sina_core::widget::{AppEvent, HostAction, HostEnv, Widget, WidgetCtx};
use waywi::prelude::*;

use crate::bar::build_notification_segment;
use crate::center::build_notification_center_surface;

pub use crate::center::max_notif_scroll_index;
pub use crate::center_card::{
    ACTION_CARD_HEIGHT, BASE_CARD_HEIGHT, action_max_scroll_x, card_height, has_multi_actions,
    visible_actions,
};
pub use crate::center_header::HEADER_HEIGHT;
pub use crate::sound::{NotificationSoundPlan, resolve_notification_sound};
pub use crate::storage::{
    DEFAULT_MAX_RAM_NOTIFICATIONS, MAX_DISK_NOTIFICATIONS, NotificationMode, PersistedStore,
    StoredNotification,
};
pub use crate::store::{NotificationItem, NotificationStore};
pub use crate::ticker::IncomingTicker;

const ACTION_SCROLL_STEP_PX: f32 = 32.0;

/// Persistent `[notifications]` and visibility configuration owned by [`NotificationsWidget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotificationsConfig {
    pub show_notifications: bool,
    pub notif_ticker_enabled: bool,
    pub notif_max_bar_icons: u8,
    pub notif_max_ram_items: u16,
}

impl Default for NotificationsConfig {
    fn default() -> Self {
        Self {
            show_notifications: true,
            notif_ticker_enabled: true,
            notif_max_bar_icons: 4,
            notif_max_ram_items: 50,
        }
    }
}

impl NotificationsConfig {
    fn load_from_doc(doc: &TomlDoc) -> Self {
        let defaults = Self::default();
        let show_notifications = doc
            .get_bool("widgets", "show_notifications")
            .unwrap_or(defaults.show_notifications);
        let notif_ticker_enabled = doc
            .get_bool_or_legacy(
                "notifications",
                "notif_ticker_enabled",
                "notifications",
                "ticker_enabled",
            )
            .unwrap_or(defaults.notif_ticker_enabled);
        let notif_max_bar_icons = doc
            .get_u8_clamped("notifications", "notif_max_bar_icons", 1, 6)
            .or_else(|| doc.get_u8_clamped("notifications", "max_bar_icons", 1, 6))
            .unwrap_or(defaults.notif_max_bar_icons);
        let notif_max_ram_items = doc
            .get_u16_clamped("notifications", "notif_max_ram_items", 20, 200)
            .or_else(|| doc.get_u16_clamped("notifications", "max_ram_items", 20, 200))
            .unwrap_or(defaults.notif_max_ram_items);
        Self {
            show_notifications,
            notif_ticker_enabled,
            notif_max_bar_icons,
            notif_max_ram_items,
        }
    }

    fn write_to_doc(self, doc: &mut TomlDoc) {
        doc.set_bool("widgets", "show_notifications", self.show_notifications);
        doc.set_bool(
            "notifications",
            "notif_ticker_enabled",
            self.notif_ticker_enabled,
        );
        doc.set_int(
            "notifications",
            "notif_max_bar_icons",
            i64::from(self.notif_max_bar_icons.clamp(1, 6)),
        );
        doc.set_int(
            "notifications",
            "notif_max_ram_items",
            i64::from(self.notif_max_ram_items.clamp(20, 200)),
        );
    }
}

/// Local hover state tracked exclusively inside the Notification Center overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum NotifCenterHover {
    #[default]
    None,
    DndButton,
    ClearButton,
    Card(u32),
    Action {
        id: u32,
        action_idx: usize,
    },
}

/// Local MVU messages handled by [`NotificationsWidget`].
#[derive(Debug, Clone)]
pub enum NotificationsMsg {
    DbusEvent(Box<NotificationEvent>),
    BarHover,
    BarLeave,
    BarPointerDown(PointerEvent),
    TickerTick,
    CenterMarqueeTick,
    CloseCenter,
    CenterHover(NotifCenterHover),
    CenterLeave(NotifCenterHover),
    CenterScroll(ScrollEvent),
    CardPointerDown { id: u32, ev: PointerEvent },
    ActionClick { id: u32, action_key: String },
    ActionScroll { id: u32, sc: ScrollEvent },
    ClearAll,
    CycleMode,
    ToggleDnd,
    SoundAssetsPreloaded(Vec<(String, Option<SoundAsset>)>),
}

/// Modular Notifications widget implementing [`Widget`].
#[derive(Debug)]
pub struct NotificationsWidget {
    pub store: NotificationStore,
    pub config: NotificationsConfig,
    pub center_hover: NotifCenterHover,
}

impl NotificationsWidget {
    /// Initializes the widget using an explicit persistence store path (primarily for isolated tests).
    #[must_use]
    pub fn init_with_store_path(
        store_path: Option<PathBuf>,
        doc: &TomlDoc,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, NotificationsMsg>,
    ) -> Self {
        let config = NotificationsConfig::load_from_doc(doc);
        let store =
            NotificationStore::load_lazy(store_path, usize::from(config.notif_max_ram_items));
        if store.mutes_sounds() {
            ctx.emit_event(AppEvent::NotificationModeChanged { mutes_sounds: true });
        }
        Self {
            store,
            config,
            center_hover: NotifCenterHover::None,
        }
    }

    #[must_use]
    pub const fn store(&self) -> &NotificationStore {
        &self.store
    }

    #[must_use]
    pub const fn mode(&self) -> NotificationMode {
        self.store.mode
    }

    #[must_use]
    pub const fn mutes_sounds(&self) -> bool {
        self.store.mutes_sounds()
    }

    fn emit_mode_changed(&self, ctx: &mut WidgetCtx<'_, NotificationsMsg>) {
        ctx.emit_event(AppEvent::NotificationModeChanged {
            mutes_sounds: self.store.mutes_sounds(),
        });
    }

    fn cycle_mode_with_feedback(&mut self, ctx: &mut WidgetCtx<'_, NotificationsMsg>) {
        let next = self.store.cycle_mode(ctx.bridge());
        self.emit_mode_changed(ctx);
        if !next.mutes_sounds() {
            // Use `play_sound_unmuted` because the shell updates `sounds_muted` asynchronously
            // upon receiving `AppEvent::NotificationModeChanged`.
            ctx.play_sound_unmuted(SoundCue::ToggleOn);
        }
    }

    fn toggle_dnd_with_feedback(&mut self, ctx: &mut WidgetCtx<'_, NotificationsMsg>) {
        self.store.toggle_dnd(ctx.bridge());
        self.emit_mode_changed(ctx);
        if !self.store.mutes_sounds() {
            ctx.play_sound_unmuted(SoundCue::ToggleOn);
        }
    }

    fn handle_dbus_event(
        &mut self,
        ev: NotificationEvent,
        ctx: &mut WidgetCtx<'_, NotificationsMsg>,
    ) {
        match ev {
            NotificationEvent::Received(notif) => {
                let suppressed = self.store.suppresses_popups();
                self.store
                    .push_incoming(*notif, self.config.notif_ticker_enabled, ctx);
                if !suppressed {
                    ctx.emit_event(AppEvent::NotificationReceived);
                }
            }
            NotificationEvent::ClosedByCaller { id } => {
                self.store.dismiss(id);
            }
            _ => {}
        }
    }

    fn handle_bar_pointer(&mut self, ev: PointerEvent, ctx: &mut WidgetCtx<'_, NotificationsMsg>) {
        match ev.button {
            Some(MouseButton::Left) => {
                let will_open = !self.store.is_center_open();
                if will_open {
                    ctx.close_other_overlays(Self::ID);
                }
                if self.store.toggle_center() {
                    self.store
                        .ensure_visible_icons(self.store.scroll_index, 12, ctx);
                    ctx.play_sound(SoundCue::MenuPopup);
                } else {
                    self.center_hover = NotifCenterHover::None;
                    ctx.play_sound(SoundCue::MenuPopdown);
                }
            }
            Some(MouseButton::Right) => {
                self.cycle_mode_with_feedback(ctx);
            }
            _ => {}
        }
    }

    fn handle_center_scroll(
        &mut self,
        sc: ScrollEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, NotificationsMsg>,
    ) {
        let step = scroll_direction_y(sc);
        if step == 0 {
            return;
        }
        let next = if step > 0 {
            self.store.scroll_index.saturating_add(step as usize)
        } else {
            self.store
                .scroll_index
                .saturating_sub(step.unsigned_abs() as usize)
        };
        self.store.maybe_load_more_from_disk(next + 10);
        let max_idx = max_notif_scroll_index(&self.store.items, env.viewport.screen_height);
        self.store.scroll_index = next.min(max_idx);
        self.store
            .ensure_visible_icons(self.store.scroll_index, 12, ctx);
    }

    fn handle_card_pointer(
        &mut self,
        id: u32,
        ev: PointerEvent,
        ctx: &mut WidgetCtx<'_, NotificationsMsg>,
    ) {
        match ev.button {
            Some(MouseButton::Right) => {
                if let Some(Some(dbus_id)) = self.store.dismiss_uid(id)
                    && let Ok(dbus) = ctx.bridge().dbus()
                {
                    // Best-effort D-Bus close notification signal; daemon may be unavailable in tests.
                    let _ = dbus
                        .notifications()
                        .close(dbus_id, NotificationCloseReason::Dismissed);
                }
            }
            Some(MouseButton::Left) => {
                if let Some((live_dbus_id, action_key, keep_resident)) =
                    self.store.take_action_and_maybe_dismiss(id)
                {
                    if let Some(key) = action_key {
                        invoke_or_route_action(live_dbus_id, &key, keep_resident, ctx);
                    } else if let Some(dbus_id) = live_dbus_id
                        && let Ok(dbus) = ctx.bridge().dbus()
                    {
                        // Best-effort D-Bus close notification signal.
                        let _ = dbus
                            .notifications()
                            .close(dbus_id, NotificationCloseReason::Dismissed);
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_action_click(
        &mut self,
        id: u32,
        action_key: &str,
        ctx: &mut WidgetCtx<'_, NotificationsMsg>,
    ) {
        let keep_resident = self.store.is_resident(id);
        let live_dbus_id = if keep_resident {
            self.store.dbus_id_for_uid(id)
        } else {
            self.store.dismiss_uid(id).flatten()
        };
        invoke_or_route_action(live_dbus_id, action_key, keep_resident, ctx);
    }

    fn handle_action_scroll(&mut self, id: u32, sc: ScrollEvent) {
        let dx = sc.delta_x.get();
        let delta_x = if sc.discrete_x != 0 {
            (sc.discrete_x as f32) * ACTION_SCROLL_STEP_PX
        } else if dx.abs() > 0.01 {
            dx * 2.5
        } else {
            let step_y = scroll_direction_y(sc);
            if step_y == 0 {
                return;
            }
            (step_y as f32) * ACTION_SCROLL_STEP_PX
        };

        let Some(item) = self.store.items.iter().find(|i| i.uid == id) else {
            return;
        };
        let max_scroll = action_max_scroll_x(item);
        if max_scroll <= 0.0 {
            self.store.action_scroll_x.remove(&id);
            return;
        }

        let current = self.store.action_scroll_x.get(&id).copied().unwrap_or(0.0);
        let next = (current + delta_x).clamp(0.0, max_scroll);
        self.store.action_scroll_x.insert(id, next);
    }
}

fn invoke_or_route_action(
    live_dbus_id: Option<u32>,
    action_key: &str,
    keep_resident: bool,
    ctx: &mut WidgetCtx<'_, NotificationsMsg>,
) {
    if let Some(req_str) = action_key.strip_prefix("bt-accept:")
        && let Ok(request_id) = req_str.parse::<u64>()
    {
        ctx.emit_event(AppEvent::BluetoothAgentDecision {
            request_id,
            accept: true,
        });
        return;
    }
    if let Some(req_str) = action_key.strip_prefix("bt-reject:")
        && let Ok(request_id) = req_str.parse::<u64>()
    {
        ctx.emit_event(AppEvent::BluetoothAgentDecision {
            request_id,
            accept: false,
        });
        return;
    }
    if let Some(dbus_id) = live_dbus_id
        && let Ok(dbus) = ctx.bridge().dbus()
    {
        // Best-effort D-Bus ActionInvoked / NotificationClosed emission.
        let _ = dbus.notifications().invoke_action(dbus_id, action_key);
        if !keep_resident {
            let _ = dbus
                .notifications()
                .close(dbus_id, NotificationCloseReason::Dismissed);
        }
    }
}

impl Widget for NotificationsWidget {
    type Msg = NotificationsMsg;

    const ID: &'static str = "notifications";

    fn init(doc: &TomlDoc, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        Self::init_with_store_path(None, doc, env, ctx)
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            NotificationsMsg::DbusEvent(ev) => self.handle_dbus_event(*ev, ctx),
            NotificationsMsg::BarHover => {
                ctx.emit_action(HostAction::SetBarHover(BarHoverTarget::Notifications));
            }
            NotificationsMsg::BarLeave => {
                ctx.emit_action(HostAction::ClearBarHover(BarHoverTarget::Notifications));
            }
            NotificationsMsg::BarPointerDown(ev) => self.handle_bar_pointer(ev, ctx),
            NotificationsMsg::TickerTick => self.store.step_ticker(),
            NotificationsMsg::CenterMarqueeTick => self.store.advance_marquee(),
            NotificationsMsg::CloseCenter => {
                if self.store.is_center_open() {
                    self.store.close_center();
                    self.center_hover = NotifCenterHover::None;
                    ctx.play_sound(SoundCue::MenuPopdown);
                }
            }
            NotificationsMsg::CenterHover(target) => {
                self.center_hover = target;
            }
            NotificationsMsg::CenterLeave(target) => {
                if self.center_hover == target {
                    self.center_hover = NotifCenterHover::None;
                }
            }
            NotificationsMsg::CenterScroll(sc) => self.handle_center_scroll(sc, env, ctx),
            NotificationsMsg::CardPointerDown { id, ev } => self.handle_card_pointer(id, ev, ctx),
            NotificationsMsg::ActionClick { id, action_key } => {
                self.handle_action_click(id, &action_key, ctx);
            }
            NotificationsMsg::ActionScroll { id, sc } => self.handle_action_scroll(id, sc),
            NotificationsMsg::ClearAll => {
                let had_items = self.store.total_count > 0;
                self.store.clear_all();
                if had_items {
                    ctx.play_sound(SoundCue::TrashEmpty);
                }
            }
            NotificationsMsg::CycleMode => self.cycle_mode_with_feedback(ctx),
            NotificationsMsg::ToggleDnd => self.toggle_dnd_with_feedback(ctx),
            NotificationsMsg::SoundAssetsPreloaded(resolved) => {
                ctx.sounds_mut().merge_preloaded(resolved);
            }
        }
    }

    fn on_hydrate(&mut self, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        let bar_count = usize::from(self.config.notif_max_bar_icons);
        self.store.ensure_visible_icons(0, bar_count, ctx);
    }

    fn on_app_event(
        &mut self,
        ev: &AppEvent,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let AppEvent::WidgetVisibilityChanged {
            key: "widgets.show_notifications",
            visible,
        } = *ev
        {
            self.config.show_notifications = visible;
            if !visible && self.store.is_center_open() {
                self.store.close_center();
            }
        }
        if let AppEvent::PushSyntheticNotification(synth) = ev {
            let suppressed = self.store.suppresses_popups();
            self.store
                .push_synthetic((**synth).clone(), self.config.notif_ticker_enabled, ctx);
            if !suppressed {
                ctx.emit_event(AppEvent::NotificationReceived);
            }
        }
    }

    fn on_ipc(
        &mut self,
        target: &str,
        action: IpcAction,
        _args: &str,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        match target {
            "notifications" | "notification" | "notif" | "nc" => {
                let was_open = self.store.is_center_open();
                let next = resolve_next(was_open, action);
                if next {
                    ctx.close_other_overlays(Self::ID);
                    self.store.open_center();
                    self.store
                        .ensure_visible_icons(self.store.scroll_index, 12, ctx);
                } else {
                    self.store.close_center();
                    self.center_hover = NotifCenterHover::None;
                }
                let now_open = self.store.is_center_open();
                if was_open != now_open {
                    ctx.play_sound(if now_open {
                        SoundCue::MenuPopup
                    } else {
                        SoundCue::MenuPopdown
                    });
                }
                true
            }
            "dnd" => {
                let want_on = resolve_next(self.store.dnd, action);
                if want_on != self.store.dnd {
                    self.toggle_dnd_with_feedback(ctx);
                }
                true
            }
            _ => false,
        }
    }

    fn subscriptions(&self, env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        if !env.startup_hydrated {
            return Subscriptions::none();
        }
        Subscriptions::new()
            .with(Dbus::notifications_with_capabilities(
                NotificationCapabilities::default()
                    | NotificationCapabilities::PERSISTENCE
                    | NotificationCapabilities::SOUND,
                |ev| NotificationsMsg::DbusEvent(Box::new(ev)),
            ))
            .when(
                !env.bar_occluded && self.store.active_ticker.is_some(),
                |s| {
                    s.with(Timer::every(
                        "notif-ticker-tick",
                        Duration::from_millis(28),
                        NotificationsMsg::TickerTick,
                    ))
                },
            )
            .when(
                !env.bar_occluded && self.store.is_center_open() && !self.store.items.is_empty(),
                |s| {
                    s.with(Timer::every(
                        "notif-center-marquee",
                        Duration::from_millis(200),
                        NotificationsMsg::CenterMarqueeTick,
                    ))
                },
            )
    }

    fn bar_view(&self, env: &HostEnv<'_>) -> Option<Element<Self::Msg>> {
        if !self.config.show_notifications {
            return None;
        }
        Some(build_notification_segment(
            &self.store,
            self.config.notif_max_bar_icons,
            env,
        ))
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if !self.store.is_center_visible() {
            return Surfaces::none();
        }
        Surfaces::new().surface(build_notification_center_surface(
            &self.store,
            self.center_hover,
            env,
        ))
    }

    fn is_animating(&self) -> bool {
        self.store.is_animating_center()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.store.advance_center_animation(now);
    }

    fn is_overlay_open(&self) -> bool {
        self.store.is_center_open()
    }

    fn close_overlay(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.store.close_center();
        self.center_hover = NotifCenterHover::None;
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        !matches!(
            msg,
            NotificationsMsg::CenterHover(_)
                | NotificationsMsg::CenterLeave(_)
                | NotificationsMsg::CenterScroll(_)
                | NotificationsMsg::CenterMarqueeTick
                | NotificationsMsg::ActionScroll { .. }
                | NotificationsMsg::CloseCenter
                | NotificationsMsg::SoundAssetsPreloaded(_)
        )
    }

    fn quick_settings_tiles(&self, _env: &HostEnv<'_>) -> Vec<QuickSettingTile> {
        let mode = self.store.mode;
        let (active, accent) = match mode {
            NotificationMode::Normal => (false, PaletteRole::Accent),
            NotificationMode::Silent => (true, PaletteRole::Peach),
            NotificationMode::Dnd => (true, PaletteRole::Red),
        };
        vec![QuickSettingTile {
            id: "notify",
            icon: mode.icon(),
            title: "Notify",
            status: String::from(mode.label()),
            active,
            accent,
            has_secondary_action: false,
        }]
    }

    fn on_quick_tile(
        &mut self,
        tile_id: &str,
        _button: MouseButton,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if tile_id == "notify" {
            self.cycle_mode_with_feedback(ctx);
            return true;
        }
        false
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![
            SettingEntry::new(
                SettingsSection::System,
                "Notifications",
                "notifications.ticker_enabled",
                "Incoming Ticker",
                SettingControl::Toggle(self.config.notif_ticker_enabled),
            ),
            SettingEntry::new(
                SettingsSection::System,
                "Notifications",
                "notifications.max_bar_icons",
                "Max Bar Icons",
                SettingControl::Stepper {
                    value: i64::from(self.config.notif_max_bar_icons),
                    min: 1,
                    max: 6,
                    step: 1,
                    suffix: "",
                },
            ),
            SettingEntry::new(
                SettingsSection::System,
                "Notifications",
                "notifications.max_ram_items",
                "RAM Cache Limit",
                SettingControl::Stepper {
                    value: i64::from(self.config.notif_max_ram_items),
                    min: 20,
                    max: 200,
                    step: 10,
                    suffix: "",
                },
            ),
        ]
    }

    fn apply_setting(
        &mut self,
        key: &str,
        value: &SettingValue,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        match (key, value) {
            ("widgets.show_notifications", SettingValue::Toggle) => {
                self.config.show_notifications = !self.config.show_notifications;
                ctx.save_config();
                ctx.play_sound(if self.config.show_notifications {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("notifications.ticker_enabled", SettingValue::Toggle) => {
                self.config.notif_ticker_enabled = !self.config.notif_ticker_enabled;
                if !self.config.notif_ticker_enabled {
                    self.store.active_ticker = None;
                }
                ctx.save_config();
                ctx.play_sound(if self.config.notif_ticker_enabled {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("notifications.max_bar_icons", SettingValue::Step(delta)) => {
                let next = (i32::from(self.config.notif_max_bar_icons) + *delta).clamp(1, 6) as u8;
                if next != self.config.notif_max_bar_icons {
                    self.config.notif_max_bar_icons = next;
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("notifications.max_ram_items", SettingValue::Step(delta)) => {
                let next =
                    (i32::from(self.config.notif_max_ram_items) + delta * 10).clamp(20, 200) as u16;
                if next != self.config.notif_max_ram_items {
                    self.config.notif_max_ram_items = next;
                    self.store.set_max_ram_items(usize::from(next));
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            _ => false,
        }
    }

    fn load_config(
        &mut self,
        doc: &TomlDoc,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.config = NotificationsConfig::load_from_doc(doc);
        if !self.config.notif_ticker_enabled {
            self.store.active_ticker = None;
        }
        self.store
            .set_max_ram_items(usize::from(self.config.notif_max_ram_items));
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        self.config.write_to_doc(doc);
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.config = NotificationsConfig::default();
        self.store
            .set_max_ram_items(usize::from(self.config.notif_max_ram_items));
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::SystemTime;

    use sina_core::anim::AnimConfig;
    use sina_core::asset::{AssetPinSet, PathAssetCache};
    use sina_core::layout::Viewport;
    use sina_core::palette::CATPPUCCIN_MOCHA;
    use sina_core::sounds::SoundEngine;
    use sina_core::types::ThemeFonts;
    use sina_core::widget::{RuntimeBridge, SharedSnapshots, SyntheticNotification};
    use waywi::compositor::hyprland::HyprlandClient;
    use waywi::dbus::{DbusClient, NotificationImageData};
    use waywi::desktop::icons::XdgIconLookup;
    use waywi::{Error, ErrorDomain, ErrorKind};

    use super::*;

    struct TestBridge {
        caps: Capabilities,
        mem: MemoryConfig,
    }

    impl Default for TestBridge {
        fn default() -> Self {
            Self {
                caps: Capabilities::new(),
                mem: MemoryConfig::balanced(),
            }
        }
    }

    fn unsupported() -> Error {
        Error::new(ErrorKind::NotSupported, ErrorDomain::Runtime, "test stub")
    }

    impl RuntimeBridge for TestBridge {
        fn quit(&mut self) {}
        fn trim_memory(&mut self) {}
        fn capabilities(&self) -> &Capabilities {
            &self.caps
        }
        fn outputs(&self) -> &[OutputInfo] {
            &[]
        }
        fn memory_config(&self) -> &MemoryConfig {
            &self.mem
        }
        fn focus(&mut self, _surface: SurfaceKey, _element: ElementKey) {}
        fn blur(&mut self, _surface: SurfaceKey) {}
        fn load_image(&mut self, _path: &Path) -> Result<ImageAsset> {
            Err(unsupported())
        }
        fn load_image_sized(&mut self, _path: &Path, _min_svg_px: u32) -> Result<ImageAsset> {
            Err(unsupported())
        }
        fn load_image_bytes(&mut self, _bytes: &[u8]) -> Result<ImageAsset> {
            Err(unsupported())
        }
        fn load_image_bytes_sized(
            &mut self,
            _bytes: &[u8],
            _min_svg_px: u32,
        ) -> Result<ImageAsset> {
            Err(unsupported())
        }
        fn load_image_static(&mut self, _bytes: &'static [u8]) -> Result<ImageAsset> {
            Err(unsupported())
        }
        fn load_image_static_sized(
            &mut self,
            _bytes: &'static [u8],
            _min_svg_px: u32,
        ) -> Result<ImageAsset> {
            Err(unsupported())
        }
        fn load_raw_image(
            &mut self,
            _width: u32,
            _height: u32,
            _rowstride: usize,
            _format: RawPixelFormat,
            _data: &[u8],
        ) -> Result<ImageAsset> {
            Err(unsupported())
        }
        fn set_image_retention(&mut self, _asset: ImageAsset, _retention: AssetRetention) -> bool {
            false
        }
        fn evict_image_pixels(&mut self, _asset: ImageAsset) -> bool {
            false
        }
        fn unload_image(&mut self, _asset: ImageAsset) -> bool {
            false
        }
        fn audio(&self) -> Result<&waywi::audio::AudioClient> {
            Err(unsupported())
        }
        fn player(&self) -> Result<&waywi::audio::AudioPlayer> {
            Err(unsupported())
        }
        fn hyprland(&self) -> Result<&HyprlandClient> {
            Err(unsupported())
        }
        fn dbus(&self) -> Result<&DbusClient> {
            Err(unsupported())
        }
        fn set_backlight_percent(&mut self, _device_name: &str, _percent: f32) -> Result<()> {
            Err(unsupported())
        }
        fn set_clipboard_text(&mut self, _text: &str) -> Result<()> {
            Err(unsupported())
        }
        fn set_clipboard_secret_text(&mut self, _text: &str) -> Result<()> {
            Err(unsupported())
        }
        fn set_clipboard(&mut self, _offers: Vec<(String, Vec<u8>)>) -> Result<()> {
            Err(unsupported())
        }
        fn set_clipboard_secret(&mut self, _offers: Vec<(String, Vec<u8>)>) -> Result<()> {
            Err(unsupported())
        }
        fn activate_toplevel(&mut self, _id: waywi::wayland_ext::ForeignToplevelId) -> Result<()> {
            Err(unsupported())
        }
        fn measure_text_cursor(
            &mut self,
            _text: &str,
            _font: &Font,
            _font_size: waywi::geometry::LogicalPx,
            _cursor_byte: usize,
        ) -> waywi::text::TextCursorMetrics {
            waywi::text::TextCursorMetrics::default()
        }
    }

    struct Harness {
        bridge: TestBridge,
        sounds: SoundEngine,
        icons: XdgIconLookup,
        assets: PathAssetCache,
        pins: AssetPinSet,
        snapshots: SharedSnapshots,
        fonts: ThemeFonts,
        store_path: PathBuf,
    }

    impl Harness {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(1);
            let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "sina-notif-widget-test-{}-{seq}",
                std::process::id()
            ));
            let store_path = dir.join("notifications.json");
            Self {
                bridge: TestBridge::default(),
                sounds: SoundEngine::new(true, true),
                icons: XdgIconLookup::new(),
                assets: PathAssetCache::default(),
                pins: AssetPinSet::default(),
                snapshots: SharedSnapshots::default(),
                fonts: ThemeFonts::default(),
                store_path,
            }
        }

        fn make_env(&self) -> HostEnv<'_> {
            HostEnv {
                viewport: Viewport::new(1920.0, 1080.0),
                palette: &CATPPUCCIN_MOCHA,
                fonts: &self.fonts,
                anim: AnimConfig::default(),
                snapshots: &self.snapshots,
                pinned_assets: &self.pins,
                asset_cache: &self.assets,
                startup_hydrated: true,
                bar_occluded: false,
                has_open_bar_popup: false,
                caffeine_active: false,
                clock_24h: true,
                clock_alt: false,
                clock_slide_pinned: false,
                tray_count: 0,
                hovered_bar: BarHoverTarget::None,
                hover_anchor_x: None,
                last_picked_color: None,
                active_tool_badge: None,
                share_picker_active: false,
                share_picker_popup_open: false,
                show_mpris: true,
                quick_tiles: &[],
                toolbox_entries: &[],
                settings_entries: &[],
            }
        }

        fn init_widget(&mut self, doc: &TomlDoc) -> (NotificationsWidget, Vec<HostAction>) {
            let env_assets = PathAssetCache::default();
            let env = HostEnv {
                viewport: Viewport::new(1920.0, 1080.0),
                palette: &CATPPUCCIN_MOCHA,
                fonts: &self.fonts,
                anim: AnimConfig::default(),
                snapshots: &self.snapshots,
                pinned_assets: &self.pins,
                asset_cache: &env_assets,
                startup_hydrated: true,
                bar_occluded: false,
                has_open_bar_popup: false,
                caffeine_active: false,
                clock_24h: true,
                clock_alt: false,
                clock_slide_pinned: false,
                tray_count: 0,
                hovered_bar: BarHoverTarget::None,
                hover_anchor_x: None,
                last_picked_color: None,
                active_tool_badge: None,
                share_picker_active: false,
                share_picker_popup_open: false,
                show_mpris: true,
                quick_tiles: &[],
                toolbox_entries: &[],
                settings_entries: &[],
            };
            let mut ctx = WidgetCtx::new(
                &mut self.bridge,
                &mut self.sounds,
                false,
                &mut self.icons,
                &mut self.assets,
            );
            let w = NotificationsWidget::init_with_store_path(
                Some(self.store_path.clone()),
                doc,
                &env,
                &mut ctx,
            );
            let (_, actions) = ctx.into_parts();
            (w, actions)
        }

        fn dispatch(
            &mut self,
            w: &mut NotificationsWidget,
            msg: NotificationsMsg,
        ) -> Vec<HostAction> {
            let env_assets = PathAssetCache::default();
            let env = HostEnv {
                viewport: Viewport::new(1920.0, 1080.0),
                palette: &CATPPUCCIN_MOCHA,
                fonts: &self.fonts,
                anim: AnimConfig::default(),
                snapshots: &self.snapshots,
                pinned_assets: &self.pins,
                asset_cache: &env_assets,
                startup_hydrated: true,
                bar_occluded: false,
                has_open_bar_popup: false,
                caffeine_active: false,
                clock_24h: true,
                clock_alt: false,
                clock_slide_pinned: false,
                tray_count: 0,
                hovered_bar: BarHoverTarget::None,
                hover_anchor_x: None,
                last_picked_color: None,
                active_tool_badge: None,
                share_picker_active: false,
                share_picker_popup_open: false,
                show_mpris: true,
                quick_tiles: &[],
                toolbox_entries: &[],
                settings_entries: &[],
            };
            let mut ctx = WidgetCtx::new(
                &mut self.bridge,
                &mut self.sounds,
                w.mutes_sounds(),
                &mut self.icons,
                &mut self.assets,
            );
            w.update(msg, &env, &mut ctx);
            ctx.into_parts().1
        }
    }

    impl Drop for Harness {
        fn drop(&mut self) {
            if let Some(parent) = self.store_path.parent() {
                // Best-effort cleanup of per-test temporary directory.
                let _ = std::fs::remove_dir_all(parent);
            }
        }
    }

    fn sample_notif(id: u32, summary: &str, body: &str) -> DesktopNotification {
        DesktopNotification {
            id,
            app_name: String::from("notify-send"),
            replaces_id: 0,
            app_icon: String::new(),
            summary: summary.to_owned(),
            body: body.to_owned(),
            actions: vec![(String::from("default"), String::from("Open"))],
            urgency: NotificationUrgency::Normal,
            expire_timeout_ms: 5000,
            received_at: SystemTime::now(),
            ..DesktopNotification::default()
        }
    }

    fn ptr_ev(button: MouseButton) -> PointerEvent {
        PointerEvent {
            position: Point::new(px(350.0), px(12.0)),
            local_position: Point::new(px(10.0), px(12.0)),
            button: Some(button),
            modifiers: Modifiers::empty(),
        }
    }

    #[test]
    fn incoming_notification_ticker_modes_and_events() {
        let mut h = Harness::new();
        let (mut w, _) = h.init_widget(&TomlDoc::new());

        let actions = h.dispatch(
            &mut w,
            NotificationsMsg::DbusEvent(Box::new(NotificationEvent::Received(Box::new(
                sample_notif(1, "Build Done", "All tests passed"),
            )))),
        );
        assert_eq!(w.store.total_count, 1);
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::Emit(AppEvent::NotificationReceived)))
        );

        let initial_x = w
            .store
            .active_ticker
            .as_ref()
            .expect("ticker active")
            .offset_x;
        h.dispatch(&mut w, NotificationsMsg::TickerTick);
        let next_x = w
            .store
            .active_ticker
            .as_ref()
            .expect("ticker still active")
            .offset_x;
        assert!(next_x < initial_x);

        // Advance until ticker completes.
        for _ in 0..250 {
            if w.store.active_ticker.is_none() {
                break;
            }
            h.dispatch(&mut w, NotificationsMsg::TickerTick);
        }
        assert!(w.store.active_ticker.is_none());

        // Right-click cycles Normal -> Silent -> DND, emitting NotificationModeChanged each time.
        let actions = h.dispatch(
            &mut w,
            NotificationsMsg::BarPointerDown(ptr_ev(MouseButton::Right)),
        );
        assert_eq!(w.store.mode, NotificationMode::Silent);
        assert!(actions.iter().any(|a| matches!(
            a,
            HostAction::Emit(AppEvent::NotificationModeChanged { mutes_sounds: true })
        )));

        let actions = h.dispatch(
            &mut w,
            NotificationsMsg::BarPointerDown(ptr_ev(MouseButton::Right)),
        );
        assert_eq!(w.store.mode, NotificationMode::Dnd);
        assert!(w.store.dnd);
        assert!(actions.iter().any(|a| matches!(
            a,
            HostAction::Emit(AppEvent::NotificationModeChanged { mutes_sounds: true })
        )));

        // Incoming notification during DND suppresses ticker and AppEvent::NotificationReceived.
        let actions = h.dispatch(
            &mut w,
            NotificationsMsg::DbusEvent(Box::new(NotificationEvent::Received(Box::new(
                sample_notif(2, "Silent", "DND active"),
            )))),
        );
        assert!(w.store.active_ticker.is_none());
        assert_eq!(w.store.total_count, 2);
        assert!(
            !actions
                .iter()
                .any(|a| matches!(a, HostAction::Emit(AppEvent::NotificationReceived)))
        );
    }

    #[test]
    fn opening_center_closes_other_overlays_and_respects_ram_cap() {
        let mut h = Harness::new();
        let (mut w, _) = h.init_widget(&TomlDoc::new());

        for i in 1..=(DEFAULT_MAX_RAM_NOTIFICATIONS as u32 + 10) {
            h.dispatch(
                &mut w,
                NotificationsMsg::DbusEvent(Box::new(NotificationEvent::Received(Box::new(
                    sample_notif(i, &format!("Alert {i}"), "Body text"),
                )))),
            );
        }
        assert_eq!(w.store.items.len(), DEFAULT_MAX_RAM_NOTIFICATIONS);
        assert_eq!(w.store.total_count, DEFAULT_MAX_RAM_NOTIFICATIONS + 10);

        let actions = h.dispatch(
            &mut w,
            NotificationsMsg::BarPointerDown(ptr_ev(MouseButton::Left)),
        );
        assert!(w.is_overlay_open());
        assert!(actions.iter().any(|a| matches!(
            a,
            HostAction::CloseOtherOverlays {
                keep: NotificationsWidget::ID
            }
        )));

        let env = h.make_env();
        assert!(w.bar_view(&env).is_some());
        // Smoke-build the Notification Center surface to verify layout/theming does not panic.
        let _surfaces = w.surfaces(&env);
    }

    #[test]
    fn synthetic_notification_uses_isolated_uid_range_and_routes_bt_decisions() {
        let mut h = Harness::new();
        let (mut w, _) = h.init_widget(&TomlDoc::new());

        // First push a normal D-Bus notification with id = 1.
        h.dispatch(
            &mut w,
            NotificationsMsg::DbusEvent(Box::new(NotificationEvent::Received(Box::new(
                sample_notif(1, "Regular", "D-Bus item"),
            )))),
        );

        // Push a synthetic Bluetooth pairing notification via AppEvent.
        let env_assets = PathAssetCache::default();
        let env = HostEnv {
            viewport: Viewport::new(1920.0, 1080.0),
            palette: &CATPPUCCIN_MOCHA,
            fonts: &h.fonts,
            anim: AnimConfig::default(),
            snapshots: &h.snapshots,
            pinned_assets: &h.pins,
            asset_cache: &env_assets,
            startup_hydrated: true,
            bar_occluded: false,
            has_open_bar_popup: false,
            caffeine_active: false,
            clock_24h: true,
            clock_alt: false,
            clock_slide_pinned: false,
            tray_count: 0,
            hovered_bar: BarHoverTarget::None,
            hover_anchor_x: None,
            last_picked_color: None,
            active_tool_badge: None,
            share_picker_active: false,
            share_picker_popup_open: false,
            show_mpris: true,
            quick_tiles: &[],
            toolbox_entries: &[],
            settings_entries: &[],
        };
        let mut ctx = WidgetCtx::new(
            &mut h.bridge,
            &mut h.sounds,
            false,
            &mut h.icons,
            &mut h.assets,
        );
        w.on_app_event(
            &AppEvent::PushSyntheticNotification(Box::new(SyntheticNotification {
                tag: String::from("bt-pair:42"),
                app_name: String::from("Bluetooth"),
                app_icon: String::from("bluetooth"),
                summary: String::from("Bluetooth Pairing"),
                body: String::from("Confirm passkey 123456"),
                actions: vec![
                    (String::from("bt-accept:42"), String::from("Accept")),
                    (String::from("bt-reject:42"), String::from("Reject")),
                ],
                urgency: NotificationUrgency::Critical,
            })),
            &env,
            &mut ctx,
        );
        let (_, actions) = ctx.into_parts();
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::Emit(AppEvent::NotificationReceived)))
        );
        assert_eq!(w.store.items.len(), 2);
        let synth_uid = w.store.items[0].uid;
        assert!(
            (0x6000_0000..0x8000_0000).contains(&synth_uid),
            "synthetic UID must reside in isolated internal range"
        );
        assert!(w.store.items[0].is_synthetic);
        assert!(has_multi_actions(&w.store.items[0]));

        // Clicking Accept emits BluetoothAgentDecision { request_id: 42, accept: true }.
        let actions = h.dispatch(
            &mut w,
            NotificationsMsg::ActionClick {
                id: synth_uid,
                action_key: String::from("bt-accept:42"),
            },
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            HostAction::Emit(AppEvent::BluetoothAgentDecision {
                request_id: 42,
                accept: true
            })
        )));
        assert_eq!(w.store.items.len(), 1);
    }

    #[test]
    fn image_data_persists_atomically_and_clear_all_removes_icons() {
        let mut h = Harness::new();
        let (mut w, _) = h.init_widget(&TomlDoc::new());

        let mut notif = sample_notif(99, "Avatar", "With raw pixel icon");
        notif.image_data = Some(NotificationImageData {
            width: 2,
            height: 2,
            rowstride: 8,
            has_alpha: true,
            bits_per_sample: 8,
            channels: 4,
            data: vec![
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
            ],
        });
        h.dispatch(
            &mut w,
            NotificationsMsg::DbusEvent(Box::new(NotificationEvent::Received(Box::new(notif)))),
        );

        let cached_path = w.store.items[0]
            .stored
            .cached_icon_path
            .clone()
            .expect("image_data cached to disk");
        assert!(Path::new(&cached_path).exists());
        assert!(h.store_path.exists());

        // Reload from disk verifies atomic JSON persistence.
        let (reloaded, _) = h.init_widget(&TomlDoc::new());
        assert_eq!(reloaded.store.total_count, 1);
        assert_eq!(reloaded.store.items[0].stored.summary, "Avatar");

        // Clear all deletes cached icons.
        h.dispatch(&mut w, NotificationsMsg::ClearAll);
        assert_eq!(w.store.total_count, 0);
        assert!(!Path::new(&cached_path).exists());
    }

    #[test]
    fn sound_plan_xdg_hints_and_dnd() {
        let mut im = sample_notif(301, "Chat", "Hello!");
        im.category = Some(String::from("im.received"));
        assert_eq!(
            resolve_notification_sound(&im, false),
            NotificationSoundPlan::ThemeName {
                primary: "message-new-instant",
                fallback_theme: Some("message"),
                fallback_preset: SoundPreset::Notification,
            }
        );

        let mut with_file = sample_notif(302, "Alarm", "Wake up");
        with_file.sound_file = Some(String::from("/usr/share/sounds/ding.oga"));
        assert_eq!(
            resolve_notification_sound(&with_file, false),
            NotificationSoundPlan::File(String::from("/usr/share/sounds/ding.oga"))
        );
        assert_eq!(
            resolve_notification_sound(&with_file, true),
            NotificationSoundPlan::Silent
        );

        let mut suppressed = sample_notif(303, "Quiet", "No chime");
        suppressed.sound_name = Some(String::from("bell"));
        suppressed.suppress_sound = true;
        assert_eq!(
            resolve_notification_sound(&suppressed, false),
            NotificationSoundPlan::Silent
        );
    }

    #[test]
    fn settings_config_quick_tile_ipc_and_affects_bar() {
        let mut h = Harness::new();
        let (mut w, _) = h.init_widget(&TomlDoc::new());

        assert!(!w.affects_bar(&NotificationsMsg::CenterMarqueeTick));
        assert!(!w.affects_bar(&NotificationsMsg::CenterHover(NotifCenterHover::DndButton)));
        assert!(!w.affects_bar(&NotificationsMsg::CenterScroll(ScrollEvent::default())));
        assert!(w.affects_bar(&NotificationsMsg::TickerTick));

        let env_assets = PathAssetCache::default();
        let env = HostEnv {
            viewport: Viewport::new(1920.0, 1080.0),
            palette: &CATPPUCCIN_MOCHA,
            fonts: &h.fonts,
            anim: AnimConfig::default(),
            snapshots: &h.snapshots,
            pinned_assets: &h.pins,
            asset_cache: &env_assets,
            startup_hydrated: true,
            bar_occluded: false,
            has_open_bar_popup: false,
            caffeine_active: false,
            clock_24h: true,
            clock_alt: false,
            clock_slide_pinned: false,
            tray_count: 0,
            hovered_bar: BarHoverTarget::None,
            hover_anchor_x: None,
            last_picked_color: None,
            active_tool_badge: None,
            share_picker_active: false,
            share_picker_popup_open: false,
            show_mpris: true,
            quick_tiles: &[],
            toolbox_entries: &[],
            settings_entries: &[],
        };
        let entries = w.settings_entries(&env);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].key, "notifications.ticker_enabled");
        assert_eq!(entries[1].key, "notifications.max_bar_icons");
        assert_eq!(entries[2].key, "notifications.max_ram_items");

        {
            let mut ctx = WidgetCtx::new(
                &mut h.bridge,
                &mut h.sounds,
                false,
                &mut h.icons,
                &mut h.assets,
            );
            assert!(w.apply_setting(
                "notifications.ticker_enabled",
                &SettingValue::Toggle,
                &env,
                &mut ctx
            ));
            assert!(w.apply_setting(
                "notifications.max_bar_icons",
                &SettingValue::Step(2),
                &env,
                &mut ctx
            ));
            assert!(w.apply_setting(
                "notifications.max_ram_items",
                &SettingValue::Step(3),
                &env,
                &mut ctx
            ));
            assert!(w.on_quick_tile("notify", MouseButton::Left, &env, &mut ctx));
            assert!(w.on_ipc("nc", IpcAction::Open, "", &env, &mut ctx));
            assert!(w.on_ipc("dnd", IpcAction::Open, "", &env, &mut ctx));
        }

        assert!(!w.config.notif_ticker_enabled);
        assert_eq!(w.config.notif_max_bar_icons, 6);
        assert_eq!(w.config.notif_max_ram_items, 80);
        assert!(w.is_overlay_open());
        assert!(w.store.dnd);

        let mut doc = TomlDoc::new();
        w.write_config(&mut doc);
        let parsed = TomlDoc::parse(&doc.to_toml());
        let (w2, _) = h.init_widget(&parsed);
        assert_eq!(w2.config, w.config);
    }
}
