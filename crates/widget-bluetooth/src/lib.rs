//! BlueZ Bluetooth management widget, top-bar/drawer metric, Quick Settings tile,
//! and interactive pairing agent popup.

mod format;
mod handlers;
mod popup;
mod state;

use std::time::{Duration, Instant};

use sina_core::config::{MetricWidgetId, TomlDoc};
use sina_core::palette::PaletteRole;
use sina_core::settings::QuickSettingTile;
use sina_core::sounds::SoundCue;
use sina_core::types::{BarHoverTarget, IpcAction, clean_dbus_error, resolve_next};
use sina_core::widget::{AppEvent, HostAction, HostEnv, SystemEvent, Widget, WidgetCtx};
use sina_ui::metric::{MetricModuleConfig, metric_module};
use waywi::prelude::*;

pub use format::bluetooth_metric;
pub use popup::BT_POPUP_WIDTH;
pub use state::{BluetoothUiState, BtDeviceMenuAction, PendingPairingPrompt};

/// Local hover targets inside the Bluetooth popup surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BtPopupHover {
    #[default]
    None,
    Power,
    Scan,
    Discoverable,
    Device(usize),
    MenuConnect,
    MenuTrust,
    MenuForget,
}

/// Messages handled by [`BluetoothWidget`].
#[derive(Debug, Clone)]
pub enum BluetoothMsg {
    BarHover,
    BarLeave,
    BarPointerDown(PointerEvent),
    TogglePower,
    ToggleScan,
    ToggleDiscoverable,
    DevicePointerDown {
        path: String,
        ev: PointerEvent,
    },
    DeviceMenuAction {
        path: String,
        action: BtDeviceMenuAction,
    },
    AgentEvent(Box<BluetoothAgentEvent>),
    AgentDecision {
        request_id: u64,
        accept: bool,
    },
    PopupScroll(ScrollEvent),
    PopupHover(BtPopupHover),
    PopupLeave(BtPopupHover),
    PendingTick,
    ClosePopup,
}

/// Modular BlueZ Bluetooth widget implementing [`Widget`].
#[derive(Debug, Default)]
pub struct BluetoothWidget {
    pub ui: BluetoothUiState,
    pub hover: BtPopupHover,
}

impl BluetoothWidget {
    /// Opens the Bluetooth popup at its default right-bar anchor (used by shell glue
    /// handling `HostAction::RequestBluetoothPopupOpen`).
    pub fn open_popup_default(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, BluetoothMsg>) {
        handlers::open_bluetooth_popup(self, None, env, ctx);
    }
}

impl Widget for BluetoothWidget {
    type Msg = BluetoothMsg;

    const ID: &'static str = "bluetooth";

    fn init(_doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        Self::default()
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            BluetoothMsg::BarHover => {
                ctx.emit_action(HostAction::SetBarHover(BarHoverTarget::Metric(
                    MetricWidgetId::Bluetooth,
                )));
            }
            BluetoothMsg::BarLeave => {
                ctx.emit_action(HostAction::ClearBarHover(BarHoverTarget::Metric(
                    MetricWidgetId::Bluetooth,
                )));
            }
            BluetoothMsg::BarPointerDown(ev) => handlers::handle_bar_pointer(self, ev, env, ctx),
            BluetoothMsg::TogglePower => handlers::handle_toggle_power(env, ctx),
            BluetoothMsg::ToggleScan => handlers::handle_toggle_scan(env, ctx),
            BluetoothMsg::ToggleDiscoverable => handlers::handle_toggle_discoverable(env, ctx),
            BluetoothMsg::DevicePointerDown { path, ev } => {
                handlers::handle_device_pointer(self, path, ev, env, ctx);
            }
            BluetoothMsg::DeviceMenuAction { path, action } => {
                handlers::handle_device_menu_action(self, path, action, env, ctx);
            }
            BluetoothMsg::AgentEvent(ev) => handlers::handle_agent_event(self, *ev, env, ctx),
            BluetoothMsg::AgentDecision { request_id, accept } => {
                handlers::handle_agent_decision(self, request_id, accept, ctx);
            }
            BluetoothMsg::PopupScroll(sc) => handlers::handle_popup_scroll(self, sc, env),
            BluetoothMsg::PopupHover(target) => self.hover = target,
            BluetoothMsg::PopupLeave(target) => {
                if self.hover == target {
                    self.hover = BtPopupHover::None;
                }
            }
            BluetoothMsg::PendingTick => self.ui.advance_pending_tick(),
            BluetoothMsg::ClosePopup => {
                if self.ui.is_popup_open() {
                    self.ui.close_popup();
                    self.hover = BtPopupHover::None;
                    ctx.play_sound(SoundCue::MenuPopdown);
                }
            }
        }
    }

    fn on_system_event(
        &mut self,
        ev: &SystemEvent<'_>,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let SystemEvent::BluetoothUpdated(snap) = ev {
            self.ui.clear_settled_pending(snap);
            let muted = ctx.sounds_muted();
            let (bridge, _, _, sounds) = ctx.all_services_mut();
            sounds.observe_bluetooth(snap, muted, bridge);
        }
    }

    fn on_app_event(
        &mut self,
        ev: &AppEvent,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let AppEvent::BluetoothAgentDecision { request_id, accept } = ev {
            handlers::handle_agent_decision(self, *request_id, *accept, ctx);
        }
    }

    fn on_dbus_result(
        &mut self,
        res: &DbusActionResult,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if !matches!(
            res.lane,
            DbusActionLane::BluetoothDevice | DbusActionLane::BluetoothAdapter
        ) {
            return false;
        }
        self.ui.pending_ops.remove(&res.target);
        self.ui.last_error = res.error.as_deref().map(clean_dbus_error);
        if res.error.is_some() {
            ctx.play_sound(SoundCue::DialogError);
        }
        true
    }

    fn on_ipc(
        &mut self,
        target: &str,
        action: IpcAction,
        _args: &str,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if !matches!(
            target.trim().to_ascii_lowercase().as_str(),
            "bluetooth" | "bt"
        ) {
            return false;
        }
        let was_open = self.ui.is_popup_open();
        let next = resolve_next(was_open, action);
        if next {
            handlers::open_bluetooth_popup(self, None, env, ctx);
        } else {
            self.ui.close_popup();
            self.hover = BtPopupHover::None;
            if was_open {
                ctx.play_sound(SoundCue::MenuPopdown);
            }
        }
        true
    }

    fn subscriptions(&self, env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        if !env.startup_hydrated {
            return Subscriptions::none();
        }
        Subscriptions::new()
            .with(Dbus::bluetooth_agent(|ev| {
                BluetoothMsg::AgentEvent(Box::new(ev))
            }))
            .when(self.ui.has_pending_ops(), |s| {
                s.with(Timer::every(
                    "bt-pending-tick",
                    Duration::from_millis(280),
                    BluetoothMsg::PendingTick,
                ))
            })
    }

    fn right_metric(
        &self,
        id: MetricWidgetId,
        env: &HostEnv<'_>,
        fixed_width: Option<f32>,
    ) -> Option<Element<Self::Msg>> {
        if id != MetricWidgetId::Bluetooth {
            return None;
        }
        Some(metric_module(
            env.palette,
            env.fonts,
            MetricModuleConfig {
                key: "mod-bluetooth",
                metric: bluetooth_metric(&env.snapshots.bluetooth),
                hovered: env.is_hovered(BarHoverTarget::Metric(MetricWidgetId::Bluetooth)),
                fixed_width,
                on_hover: Some(BluetoothMsg::BarHover),
                on_leave: Some(BluetoothMsg::BarLeave),
                on_pointer_down: Some(BluetoothMsg::BarPointerDown),
                on_scroll: None,
            },
        ))
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if self.ui.is_popup_visible() {
            Surfaces::new().surface(popup::build_bluetooth_popup_surface(self, env))
        } else {
            Surfaces::none()
        }
    }

    fn tooltip(&self, target: BarHoverTarget, env: &HostEnv<'_>) -> Option<String> {
        if target == BarHoverTarget::Metric(MetricWidgetId::Bluetooth) {
            Some(bluetooth_metric(&env.snapshots.bluetooth).tooltip)
        } else {
            None
        }
    }

    fn is_animating(&self) -> bool {
        self.ui.is_animating_popup()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.ui.advance_popup_animation(now);
    }

    fn is_overlay_open(&self) -> bool {
        self.ui.is_popup_open()
    }

    fn close_overlay(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.ui.close_popup();
        self.hover = BtPopupHover::None;
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        matches!(
            msg,
            BluetoothMsg::BarHover
                | BluetoothMsg::BarLeave
                | BluetoothMsg::BarPointerDown(_)
                | BluetoothMsg::TogglePower
        )
    }

    fn quick_settings_tiles(&self, env: &HostEnv<'_>) -> Vec<QuickSettingTile> {
        let bt_on = env.snapshots.bluetooth.adapters.iter().any(|a| a.powered);
        let bt_connected = env
            .snapshots
            .bluetooth
            .devices
            .iter()
            .filter(|d| d.connected)
            .count();
        let status = if !bt_on {
            String::from("Off")
        } else if bt_connected > 0 {
            format!("On · {bt_connected}")
        } else {
            String::from("On")
        };
        vec![QuickSettingTile {
            id: "bluetooth",
            icon: "\u{f293}",
            title: "Bluetooth",
            status,
            active: bt_on,
            accent: PaletteRole::Blue,
            has_secondary_action: true,
        }]
    }

    fn on_quick_tile(
        &mut self,
        tile_id: &str,
        button: MouseButton,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if tile_id != "bluetooth" {
            return false;
        }
        match button {
            MouseButton::Left => handlers::handle_toggle_power(env, ctx),
            MouseButton::Right => handlers::open_bluetooth_popup(self, None, env, ctx),
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use sina_core::anim::AnimConfig;
    use sina_core::asset::{AssetPinSet, PathAssetCache};
    use sina_core::palette::ColorPaletteId;
    use sina_core::sounds::SoundEngine;
    use sina_core::types::ThemeFonts;
    use sina_core::widget::{RuntimeBridge, SharedSnapshots};
    use waywi::dbus::{BluetoothAdapter, BluetoothDevice};
    use waywi::desktop::icons::XdgIconLookup;

    use super::*;

    struct DummyBridge {
        caps: Capabilities,
        mem: MemoryConfig,
    }

    impl DummyBridge {
        fn new() -> Self {
            Self {
                caps: Capabilities::default(),
                mem: MemoryConfig::balanced(),
            }
        }
    }

    impl RuntimeBridge for DummyBridge {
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
        fn load_image(&mut self, _path: &std::path::Path) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_image_sized(&mut self, _path: &std::path::Path, _min: u32) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_image_bytes(&mut self, _bytes: &[u8]) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_image_bytes_sized(&mut self, _bytes: &[u8], _min: u32) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_image_static(&mut self, _bytes: &'static [u8]) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_image_static_sized(
            &mut self,
            _bytes: &'static [u8],
            _min: u32,
        ) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn load_raw_image(
            &mut self,
            _w: u32,
            _h: u32,
            _rs: usize,
            _fmt: RawPixelFormat,
            _data: &[u8],
        ) -> Result<ImageAsset> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn set_image_retention(&mut self, _asset: ImageAsset, _ret: AssetRetention) -> bool {
            false
        }
        fn evict_image_pixels(&mut self, _asset: ImageAsset) -> bool {
            false
        }
        fn unload_image(&mut self, _asset: ImageAsset) -> bool {
            false
        }
        fn audio(&self) -> Result<&waywi::audio::AudioClient> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn player(&self) -> Result<&waywi::audio::AudioPlayer> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn hyprland(&self) -> Result<&waywi::compositor::hyprland::HyprlandClient> {
            Err(WaywiError::invalid_state("stub bridge"))
        }
        fn dbus(&self) -> Result<&waywi::dbus::DbusClient> {
            Err(WaywiError::invalid_state("no dbus in unit test"))
        }
        fn set_backlight_percent(&mut self, _dev: &str, _pct: f32) -> Result<()> {
            Ok(())
        }
        fn set_clipboard_text(&mut self, _text: &str) -> Result<()> {
            Ok(())
        }
        fn set_clipboard_secret_text(&mut self, _text: &str) -> Result<()> {
            Ok(())
        }
        fn set_clipboard(&mut self, _offers: Vec<(String, Vec<u8>)>) -> Result<()> {
            Ok(())
        }
        fn set_clipboard_secret(&mut self, _offers: Vec<(String, Vec<u8>)>) -> Result<()> {
            Ok(())
        }
        fn activate_toplevel(&mut self, _id: waywi::wayland_ext::ForeignToplevelId) -> Result<()> {
            Ok(())
        }
        fn measure_text_cursor(
            &mut self,
            _text: &str,
            _font: &Font,
            _font_size: LogicalPx,
            _cursor_byte: usize,
        ) -> waywi::text::TextCursorMetrics {
            waywi::text::TextCursorMetrics::default()
        }
    }

    fn make_env<'a>(
        snapshots: &'a SharedSnapshots,
        fonts: &'a ThemeFonts,
        pins: &'a AssetPinSet,
        cache: &'a PathAssetCache,
    ) -> HostEnv<'a> {
        HostEnv {
            viewport: sina_core::layout::Viewport::default(),
            palette: ColorPaletteId::CatppuccinMocha.palette(),
            fonts,
            anim: AnimConfig::default(),
            snapshots,
            pinned_assets: pins,
            asset_cache: cache,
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

    #[test]
    fn metric_formatting_bar_open_closes_other_overlays_and_pairing_emits_synthetic_notif() {
        let snaps = SharedSnapshots {
            bluetooth: BluetoothSnapshot {
                adapters: vec![BluetoothAdapter {
                    object_path: String::from("/org/bluez/hci0"),
                    name: String::from("hci0"),
                    alias: String::from("ThinkPad BT"),
                    powered: true,
                    ..BluetoothAdapter::default()
                }],
                devices: vec![BluetoothDevice {
                    object_path: String::from("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF"),
                    adapter_path: String::from("/org/bluez/hci0"),
                    name: String::from("WH-1000XM5"),
                    alias: String::from("XM5"),
                    connected: true,
                    paired: true,
                    battery_percentage: Some(85),
                    ..BluetoothDevice::default()
                }],
            },
            ..SharedSnapshots::default()
        };

        let m = bluetooth_metric(&snaps.bluetooth);
        assert_eq!(m.joined_text(), "\u{f00b1} connected\n\u{f0949} 85%");
        assert!(m.tooltip.contains("XM5 (85% Battery)"));

        let fonts = ThemeFonts::default();
        let pins = AssetPinSet::default();
        let cache = PathAssetCache::with_cap(16);
        let env = make_env(&snaps, &fonts, &pins, &cache);
        let mut bridge = DummyBridge::new();
        let mut sounds = SoundEngine::default();
        let mut icons = XdgIconLookup::new();
        let mut mut_cache = PathAssetCache::with_cap(16);
        let mut ctx = WidgetCtx::new(&mut bridge, &mut sounds, true, &mut icons, &mut mut_cache);

        let mut widget = BluetoothWidget::init(&TomlDoc::new(), &env, &mut ctx);

        // Bar left-click opens popup AND emits CloseOtherOverlays.
        widget.update(
            BluetoothMsg::BarPointerDown(PointerEvent {
                position: Point::new(px(1500.0), px(12.0)),
                local_position: Point::ZERO,
                button: Some(MouseButton::Left),
                modifiers: Modifiers::empty(),
            }),
            &env,
            &mut ctx,
        );
        assert!(widget.is_overlay_open());

        // Pairing request emits PushSyntheticNotification with stable tag `bt-pair:<id>`.
        widget.update(
            BluetoothMsg::AgentEvent(Box::new(BluetoothAgentEvent::Request(
                BluetoothAgentRequest::RequestConfirmation {
                    request_id: 42,
                    device_path: String::from("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF"),
                    passkey: 123_456,
                },
            ))),
            &env,
            &mut ctx,
        );
        assert_eq!(
            widget.ui.pending_prompt.as_ref().map(|p| p.request_id),
            Some(42)
        );
        let (_, actions) = ctx.into_parts();
        assert!(actions.iter().any(|a| matches!(
            a,
            HostAction::CloseOtherOverlays { keep } if *keep == BluetoothWidget::ID
        )));
        assert!(actions.iter().any(|a| matches!(
            a,
            HostAction::Emit(AppEvent::PushSyntheticNotification(n)) if n.tag == "bt-pair:42"
        )));

        // AppEvent::BluetoothAgentDecision clears pending_prompt cleanly.
        let mut ctx2 = WidgetCtx::new(&mut bridge, &mut sounds, true, &mut icons, &mut mut_cache);
        widget.on_app_event(
            &AppEvent::BluetoothAgentDecision {
                request_id: 42,
                accept: true,
            },
            &env,
            &mut ctx2,
        );
        assert!(widget.ui.pending_prompt.is_none());

        // D-Bus result consumes BluetoothDevice/Adapter lanes only.
        widget.ui.set_pending(
            String::from("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF"),
            "connecting",
        );
        let bt_err = DbusActionResult {
            lane: DbusActionLane::BluetoothDevice,
            bus: DbusBus::System,
            operation: String::from("Device1.Connect"),
            target: String::from("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF"),
            error: Some(String::from(
                "D-Bus error: org.bluez.Error.Failed: Host is down",
            )),
            reply: DbusActionReply::Unit,
        };
        assert!(widget.on_dbus_result(&bt_err, &env, &mut ctx2));
        assert!(!widget.ui.has_pending_ops());
        assert_eq!(widget.ui.last_error.as_deref(), Some("Host is down"));
    }
}
