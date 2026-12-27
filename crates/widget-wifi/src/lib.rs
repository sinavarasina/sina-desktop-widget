//! Dual-backend (`iwd` + `NetworkManager`) Wi-Fi management widget, top-bar/drawer metric,
//! Quick Settings tile, frequency band/channel inspection, hotspot, VPN strip, and secret agent popup.

mod format;
mod handlers;
mod popup;
mod state;

use std::time::{Duration, Instant};

use sina_core::config::{MetricWidgetId, TomlDoc, WifiBackendPref};
use sina_core::palette::PaletteRole;
use sina_core::settings::{
    QuickSettingTile, SettingControl, SettingEntry, SettingValue, SettingsSection,
};
use sina_core::sounds::SoundCue;
use sina_core::types::{BarHoverTarget, IpcAction, clean_dbus_error, resolve_next};
use sina_core::widget::{HostAction, HostEnv, SystemEvent, Widget, WidgetCtx};
use sina_ui::metric::{MetricModuleConfig, metric_module};
use waywi::dbus::{IwdAgentEvent, IwdSnapshot, NmSecretAgentEvent, PrimaryWifiBackend};
use waywi::prelude::*;

pub use format::{wifi_bar_needs_marquee, wifi_metric};
pub use popup::WIFI_POPUP_WIDTH;
pub use state::{
    PendingApStart, PromptBackend, WifiAgentPrompt, WifiApField, WifiBand, WifiBandFilter,
    WifiDeviceSummary, WifiMenuAction, WifiNetworkRow, WifiPromptField, WifiSecurityKind,
    WifiUiState, WifiVpnRow, dbm_to_percent, format_band_channel, freq_to_channel, signal_icon,
};

/// Local hover targets inside the Wi-Fi popup surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WifiPopupHover {
    #[default]
    None,
    Power,
    Scan,
    Interface(usize),
    BandFilter(WifiBandFilter),
    ApToggle,
    ApBand,
    ApStop,
    ApEcho,
    ApSubmit,
    ApCancel,
    HiddenToggle,
    HiddenSubmit,
    HiddenCancel,
    PromptEcho,
    PromptSubmit,
    PromptCancel,
    Network(usize),
    MenuConnect,
    MenuAutoConnect,
    MenuForget,
    Vpn(usize),
}

/// Messages handled by [`WifiWidget`].
#[derive(Debug, Clone)]
pub enum WifiMsg {
    BarHover,
    BarLeave,
    BarPointerDown(PointerEvent),
    OpenPopup,
    ClosePopup,
    TogglePower,
    Scan,
    SelectInterface(String),
    SetBandFilter(WifiBandFilter),
    ToggleHidden,
    ToggleApConfig,
    ApFocusField(WifiApField),
    ApToggleEcho,
    ApToggleBand,
    ApStart,
    ApStop,
    NetworkPointerDown {
        path: String,
        ev: PointerEvent,
    },
    NetworkMenuAction {
        path: String,
        action: WifiMenuAction,
    },
    ToggleVpn {
        connection_path: String,
        active_path: Option<String>,
    },
    InputKey(KeyEvent),
    InputIme(ImeEvent),
    PromptToggleEcho,
    PromptSubmit,
    PromptCancel,
    HiddenSubmit,
    PopupScroll(ScrollEvent),
    PopupHover(WifiPopupHover),
    PopupLeave(WifiPopupHover),
    PendingTick,
    MarqueeTick,
    IwdAgentEvent(Box<IwdAgentEvent>),
    NmSecretAgentEvent(Box<NmSecretAgentEvent>),
}

/// Modular dual-backend (`iwd` + `NetworkManager`) Wi-Fi widget implementing [`Widget`].
#[derive(Debug, Default)]
pub struct WifiWidget {
    pub backend_pref: WifiBackendPref,
    pub ui: WifiUiState,
    pub hover: WifiPopupHover,
    pub(crate) cached_iwd: Option<IwdSnapshot>,
    bar_needs_marquee: bool,
    hostname: Option<String>,
}

impl WifiWidget {
    pub(crate) fn effective_iwd<'a>(&'a self, env: &'a HostEnv<'a>) -> &'a IwdSnapshot {
        if !env.snapshots.iwd.devices.is_empty() || !env.snapshots.iwd.adapters.is_empty() {
            &env.snapshots.iwd
        } else if let Some(ref cached) = self.cached_iwd {
            cached
        } else {
            &env.snapshots.iwd
        }
    }

    pub(crate) fn default_hotspot_ssid(&mut self) -> String {
        if self.hostname.is_none() {
            self.hostname = std::fs::read_to_string("/proc/sys/kernel/hostname")
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
        }
        self.hostname
            .as_deref()
            .map_or_else(|| String::from("Sina-Hotspot"), |h| format!("{h}-Hotspot"))
    }

    /// Opens the Wi-Fi popup anchored near the default right-bar slot (used by shell glue
    /// handling `HostAction::RequestWifiPopupOpen`).
    pub fn open_popup_default(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, WifiMsg>) {
        handlers::open_wifi_popup(self, None, env, ctx);
    }
}

impl Widget for WifiWidget {
    type Msg = WifiMsg;

    const ID: &'static str = "wifi";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let backend_pref = doc
            .get_str("wifi", "backend")
            .and_then(WifiBackendPref::parse)
            .unwrap_or_default();
        Self {
            backend_pref,
            ..Self::default()
        }
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            WifiMsg::BarHover => {
                ctx.emit_action(HostAction::SetBarHover(BarHoverTarget::Metric(
                    MetricWidgetId::Wifi,
                )));
            }
            WifiMsg::BarLeave => {
                ctx.emit_action(HostAction::ClearBarHover(BarHoverTarget::Metric(
                    MetricWidgetId::Wifi,
                )));
            }
            WifiMsg::BarPointerDown(ev) => handlers::handle_bar_pointer(self, ev, env, ctx),
            WifiMsg::OpenPopup => handlers::open_wifi_popup(self, None, env, ctx),
            WifiMsg::ClosePopup => {
                if self.ui.is_popup_open() {
                    handlers::close_wifi_popup_with_cancel(self, ctx);
                    ctx.play_sound(SoundCue::MenuPopdown);
                }
            }
            WifiMsg::TogglePower => handlers::handle_toggle_power(self, env, ctx),
            WifiMsg::Scan => handlers::handle_scan(self, env, ctx),
            WifiMsg::SelectInterface(name) => {
                self.ui.selected_interface = Some(name);
                self.ui.scroll_index = 0;
                self.ui.menu_path = None;
                ctx.play_sound(SoundCue::TabChanged);
            }
            WifiMsg::SetBandFilter(filter) => {
                self.ui.band_filter = filter;
                self.ui.scroll_index = 0;
                ctx.play_sound(SoundCue::TabChanged);
            }
            WifiMsg::ToggleHidden => {
                self.ui.toggle_hidden_ssid();
                ctx.play_sound(SoundCue::TabChanged);
            }
            WifiMsg::ToggleApConfig => handlers::handle_toggle_ap_config(self, env, ctx),
            WifiMsg::ApFocusField(field) => {
                self.ui.ap_active_field = field;
                self.ui.remeasure_active_input(env.fonts, ctx.bridge_mut());
            }
            WifiMsg::ApToggleEcho => {
                self.ui.ap_show_pass = !self.ui.ap_show_pass;
                self.ui.remeasure_active_input(env.fonts, ctx.bridge_mut());
            }
            WifiMsg::ApToggleBand => {
                self.ui.ap_band_5ghz = !self.ui.ap_band_5ghz;
                ctx.play_sound(SoundCue::TabChanged);
            }
            WifiMsg::ApStart => handlers::handle_ap_start(self, env, ctx),
            WifiMsg::ApStop => handlers::handle_ap_stop(self, env, ctx),
            WifiMsg::NetworkPointerDown { path, ev } => {
                handlers::handle_network_pointer(self, path, ev, env, ctx);
            }
            WifiMsg::NetworkMenuAction { path, action } => {
                handlers::handle_network_menu_action(self, path, action, env, ctx);
            }
            WifiMsg::ToggleVpn {
                connection_path,
                active_path,
            } => handlers::handle_vpn_toggle(self, connection_path, active_path, ctx),
            WifiMsg::InputKey(ev) => handlers::handle_input_key(self, &ev, env, ctx),
            WifiMsg::InputIme(ev) => handlers::handle_input_ime(self, &ev, env, ctx),
            WifiMsg::PromptToggleEcho => {
                self.ui.show_passphrase = !self.ui.show_passphrase;
                self.ui.remeasure_active_input(env.fonts, ctx.bridge_mut());
            }
            WifiMsg::PromptSubmit => handlers::handle_prompt_submit(self, ctx),
            WifiMsg::PromptCancel => handlers::handle_prompt_cancel(self, ctx),
            WifiMsg::HiddenSubmit => handlers::handle_hidden_submit(self, env, ctx),
            WifiMsg::PopupScroll(sc) => handlers::handle_popup_scroll(self, sc, env),
            WifiMsg::PopupHover(target) => self.hover = target,
            WifiMsg::PopupLeave(target) => {
                if self.hover == target {
                    self.hover = WifiPopupHover::None;
                }
            }
            WifiMsg::PendingTick => self.ui.advance_pending_tick(),
            WifiMsg::MarqueeTick => self.ui.advance_marquee(),
            WifiMsg::IwdAgentEvent(ev) => handlers::handle_iwd_agent_event(self, *ev, env, ctx),
            WifiMsg::NmSecretAgentEvent(ev) => {
                handlers::handle_nm_secret_agent_event(self, *ev, env, ctx);
            }
        }
    }

    fn on_system_event(
        &mut self,
        ev: &SystemEvent<'_>,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        match ev {
            SystemEvent::IwdUpdated(snap) => {
                handlers::handle_iwd_updated(self, snap, env, ctx);
                self.bar_needs_marquee = wifi_bar_needs_marquee(
                    env.snapshots,
                    snap,
                    self.ui.selected_interface.as_deref(),
                );
            }
            SystemEvent::NetworkManagerUpdated(snap) => {
                handlers::handle_nm_updated(self, snap);
                self.bar_needs_marquee = wifi_bar_needs_marquee(
                    env.snapshots,
                    self.effective_iwd(env),
                    self.ui.selected_interface.as_deref(),
                );
            }
            SystemEvent::NetworkSampled(_) => {
                self.bar_needs_marquee = wifi_bar_needs_marquee(
                    env.snapshots,
                    self.effective_iwd(env),
                    self.ui.selected_interface.as_deref(),
                );
            }
            _ => {}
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
            DbusActionLane::Iwd | DbusActionLane::NetworkManager
        ) {
            return false;
        }
        self.ui.pending_ops.remove(&res.target);
        if let Some(err) = res.error.as_deref() {
            self.ui.clear_pending_ap_start();
            self.ui.pending_ap_stop_to_station = None;
            self.ui.last_error = Some(clean_dbus_error(err));
            ctx.play_sound(SoundCue::DialogError);
        } else {
            self.ui.last_error = None;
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
            "wifi" | "wlan" | "wireless"
        ) {
            return false;
        }
        let was_open = self.ui.is_popup_open();
        let next = resolve_next(was_open, action);
        if next {
            handlers::open_wifi_popup(self, None, env, ctx);
        } else {
            handlers::close_wifi_popup_with_cancel(self, ctx);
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
        let iwd = self.effective_iwd(env);
        let backend = WifiUiState::resolved_backend(env.snapshots, iwd);
        let iwd_active = cfg!(feature = "wifi-iwd") && backend == PrimaryWifiBackend::Iwd;
        let nm_active = cfg!(feature = "wifi-nm") && backend == PrimaryWifiBackend::NetworkManager;
        let needs_pending = self.ui.has_pending_ops() || iwd.devices.iter().any(|d| d.scanning);
        let needs_marquee = self.ui.is_popup_open()
            || (!env.bar_occluded
                && wifi_bar_needs_marquee(
                    env.snapshots,
                    iwd,
                    self.ui.selected_interface.as_deref(),
                ));

        Subscriptions::new()
            .when(iwd_active && !cfg!(test), |s| {
                s.with(Dbus::iwd_agent(|ev| WifiMsg::IwdAgentEvent(Box::new(ev))))
            })
            .when(nm_active && !cfg!(test), |s| {
                s.with(Dbus::nm_secret_agent(|ev| {
                    WifiMsg::NmSecretAgentEvent(Box::new(ev))
                }))
            })
            .when(needs_pending, |s| {
                s.with(Timer::every(
                    "wifi-pending-tick",
                    Duration::from_millis(280),
                    WifiMsg::PendingTick,
                ))
            })
            .when(needs_marquee, |s| {
                s.with(Timer::every(
                    "wifi-marquee",
                    Duration::from_millis(240),
                    WifiMsg::MarqueeTick,
                ))
            })
    }

    fn right_metric(
        &self,
        id: MetricWidgetId,
        env: &HostEnv<'_>,
        fixed_width: Option<f32>,
    ) -> Option<Element<Self::Msg>> {
        if id != MetricWidgetId::Wifi {
            return None;
        }
        Some(metric_module(
            env.palette,
            env.fonts,
            MetricModuleConfig {
                key: "mod-wifi",
                metric: wifi_metric(
                    env.snapshots,
                    self.effective_iwd(env),
                    self.ui.selected_interface.as_deref(),
                    self.ui.marquee_tick,
                ),
                hovered: env.is_hovered(BarHoverTarget::Metric(MetricWidgetId::Wifi)),
                fixed_width,
                on_hover: Some(WifiMsg::BarHover),
                on_leave: Some(WifiMsg::BarLeave),
                on_pointer_down: Some(WifiMsg::BarPointerDown),
                on_scroll: None,
            },
        ))
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if self.ui.is_popup_visible() {
            Surfaces::new().surface(popup::build_wifi_popup_surface(self, env))
        } else {
            Surfaces::none()
        }
    }

    fn tooltip(&self, target: BarHoverTarget, env: &HostEnv<'_>) -> Option<String> {
        if target == BarHoverTarget::Metric(MetricWidgetId::Wifi) {
            Some(
                wifi_metric(
                    env.snapshots,
                    self.effective_iwd(env),
                    self.ui.selected_interface.as_deref(),
                    self.ui.marquee_tick,
                )
                .tooltip,
            )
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

    fn close_overlay(&mut self, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        handlers::close_wifi_popup_with_cancel(self, ctx);
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        match msg {
            WifiMsg::BarHover
            | WifiMsg::BarLeave
            | WifiMsg::BarPointerDown(_)
            | WifiMsg::TogglePower
            | WifiMsg::ApStart
            | WifiMsg::ApStop => true,
            WifiMsg::MarqueeTick => self.bar_needs_marquee,
            _ => false,
        }
    }

    fn quick_settings_tiles(&self, env: &HostEnv<'_>) -> Vec<QuickSettingTile> {
        let Some(wifi_dev) = WifiUiState::active_device(
            env.snapshots,
            self.effective_iwd(env),
            self.ui.selected_interface.as_deref(),
        ) else {
            return Vec::new();
        };
        let (status, accent) = if !wifi_dev.powered {
            (String::from("Off"), PaletteRole::Teal)
        } else if wifi_dev.ap_started {
            (
                format!("AP · {}", wifi_dev.ap_ssid.as_deref().unwrap_or("Hotspot")),
                PaletteRole::Peach,
            )
        } else if let Some(ssid) = wifi_dev.connected_ssid {
            (ssid, PaletteRole::Teal)
        } else {
            (String::from("On"), PaletteRole::Teal)
        };
        vec![QuickSettingTile {
            id: "wifi",
            icon: "\u{f1eb}",
            title: "Wi-Fi",
            status,
            active: wifi_dev.powered,
            accent,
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
        if tile_id != "wifi" {
            return false;
        }
        match button {
            MouseButton::Left => handlers::handle_toggle_power(self, env, ctx),
            MouseButton::Right => handlers::open_wifi_popup(self, None, env, ctx),
            _ => {}
        }
        true
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![SettingEntry::new(
            SettingsSection::System,
            "Wi-Fi",
            "wifi.backend",
            "Wi-Fi Backend",
            SettingControl::Dropdown {
                selected: self.backend_pref.index(),
                options: WifiBackendPref::ALL
                    .into_iter()
                    .map(|p| p.label().to_owned())
                    .collect(),
            },
        )]
    }

    fn apply_setting(
        &mut self,
        key: &str,
        value: &SettingValue,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if key == "wifi.backend"
            && let SettingValue::SelectIndex(idx) = value
        {
            let next = WifiBackendPref::from_index(*idx);
            if next != self.backend_pref {
                self.backend_pref = next;
                self.ui.selected_interface = None;
                self.ui.scroll_index = 0;
                self.ui.menu_path = None;
                ctx.save_config();
                ctx.play_sound(SoundCue::TabChanged);
            }
            return true;
        }
        false
    }

    fn load_config(
        &mut self,
        doc: &TomlDoc,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.backend_pref = doc
            .get_str("wifi", "backend")
            .and_then(WifiBackendPref::parse)
            .unwrap_or_default();
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        doc.set_str("wifi", "backend", self.backend_pref.as_str());
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.backend_pref = WifiBackendPref::Auto;
        self.ui.selected_interface = None;
        self.ui.band_filter = WifiBandFilter::All;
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
    use waywi::dbus::{
        IwdAccessPointState, IwdAdapter, IwdAgentEvent, IwdAgentRequest, IwdDevice, IwdDeviceMode,
        IwdNetwork, IwdSecurity, IwdSnapshot, IwdStationState,
    };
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

    fn sample_iwd() -> IwdSnapshot {
        IwdSnapshot {
            adapters: vec![IwdAdapter {
                path: String::from("/net/connman/iwd/0"),
                name: String::from("phy0"),
                powered: true,
                vendor: None,
                model: None,
                supported_modes: vec![String::from("station"), String::from("ap")],
            }],
            devices: vec![IwdDevice {
                path: String::from("/net/connman/iwd/0/3"),
                adapter_path: String::from("/net/connman/iwd/0"),
                name: String::from("wlan0"),
                powered: true,
                station_state: Some(IwdStationState::Connected),
                connected_network_path: Some(String::from("/net/connman/iwd/0/3/net_home")),
                ..IwdDevice::default()
            }],
            networks: vec![
                IwdNetwork {
                    path: String::from("/net/connman/iwd/0/3/net_home"),
                    device_path: String::from("/net/connman/iwd/0/3"),
                    ssid: String::from("SinaHome5G"),
                    security: IwdSecurity::Psk,
                    connected: true,
                    signal_dbm: Some(-54),
                    known_network_path: Some(String::from("/net/connman/iwd/known/home")),
                },
                IwdNetwork {
                    path: String::from("/net/connman/iwd/0/3/net_guest"),
                    device_path: String::from("/net/connman/iwd/0/3"),
                    ssid: String::from("GuestNet"),
                    security: IwdSecurity::Psk,
                    connected: false,
                    signal_dbm: Some(-70),
                    known_network_path: None,
                },
            ],
            known_networks: Vec::new(),
        }
    }

    #[test]
    fn metric_marquee_agent_prompt_close_cancel_and_ap_validation() {
        let mut snaps = SharedSnapshots::default();
        snaps.net_stack.iwd_running = true;
        snaps.iwd = sample_iwd();
        let fonts = ThemeFonts::default();
        let pins = AssetPinSet::default();
        let cache = PathAssetCache::with_cap(16);
        let env = make_env(&snaps, &fonts, &pins, &cache);

        let mut bridge = DummyBridge::new();
        let mut sounds = SoundEngine::default();
        let mut icons = XdgIconLookup::new();
        let mut mut_cache = PathAssetCache::with_cap(16);
        let doc = TomlDoc::new();

        let mut ctx = WidgetCtx::new(&mut bridge, &mut sounds, true, &mut icons, &mut mut_cache);
        let mut widget = WifiWidget::init(&doc, &env, &mut ctx);

        // Agent prompt opens popup and emits CloseOtherOverlays.
        widget.update(
            WifiMsg::IwdAgentEvent(Box::new(IwdAgentEvent::Request(
                IwdAgentRequest::Passphrase {
                    request_id: 77,
                    network_path: String::from("/net/connman/iwd/0/3/net_guest"),
                },
            ))),
            &env,
            &mut ctx,
        );
        assert!(widget.is_overlay_open());
        assert_eq!(
            widget.ui.pending_prompt.as_ref().map(|p| p.ssid.as_str()),
            Some("GuestNet")
        );
        let (_, actions) = ctx.into_parts();
        assert!(actions.iter().any(|a| matches!(
            a,
            HostAction::CloseOtherOverlays { keep } if *keep == WifiWidget::ID
        )));

        // close_overlay MUST cancel and clear active agent prompt.
        let mut ctx2 = WidgetCtx::new(&mut bridge, &mut sounds, true, &mut icons, &mut mut_cache);
        widget.close_overlay(&env, &mut ctx2);
        assert!(!widget.is_overlay_open());
        assert!(widget.ui.pending_prompt.is_none());

        // Metric formats connected SSID + signal and scrolls via marquee.
        let m0 = wifi_metric(&snaps, &snaps.iwd, None, 0);
        assert!(m0.joined_text().contains("SinaHom"));
        assert!(m0.joined_text().contains("60%"));
        assert!(wifi_bar_needs_marquee(&snaps, &snaps.iwd, None));
        let m8 = wifi_metric(&snaps, &snaps.iwd, None, 8);
        assert_ne!(m0.joined_text(), m8.joined_text());

        // Quick Settings tile reports SSID and active state.
        let tiles = widget.quick_settings_tiles(&env);
        assert_eq!(tiles.len(), 1);
        assert_eq!(tiles[0].id, "wifi");
        assert!(tiles[0].active);
        assert_eq!(tiles[0].status, "SinaHome5G");

        // AP config validates passphrase length cleanly.
        widget.update(WifiMsg::ToggleApConfig, &env, &mut ctx2);
        assert!(widget.ui.ap_config_mode);
        widget.update(WifiMsg::ApStart, &env, &mut ctx2);
        assert!(widget.ui.last_error.is_some());
        assert!(widget.ui.ap_config_mode);

        // Active AP metric displays 5G band and hotspot status.
        snaps.iwd.devices[0].mode = IwdDeviceMode::Ap;
        snaps.iwd.devices[0].access_point = Some(IwdAccessPointState {
            started: true,
            name: Some(String::from("Sina-Hotspot")),
            frequency_mhz: Some(5180),
            has_clients: true,
        });
        let ap_m = wifi_metric(&snaps, &snaps.iwd, None, 0);
        assert!(ap_m.joined_text().contains("5G"));
        assert!(ap_m.tooltip.contains("Clients active"));
    }

    #[test]
    fn dbus_result_consumes_only_iwd_lane() {
        let snaps = SharedSnapshots::default();
        let fonts = ThemeFonts::default();
        let pins = AssetPinSet::default();
        let cache = PathAssetCache::with_cap(16);
        let env = make_env(&snaps, &fonts, &pins, &cache);
        let mut bridge = DummyBridge::new();
        let mut sounds = SoundEngine::default();
        let mut icons = XdgIconLookup::new();
        let mut mut_cache = PathAssetCache::with_cap(16);
        let mut ctx = WidgetCtx::new(&mut bridge, &mut sounds, true, &mut icons, &mut mut_cache);

        let mut widget = WifiWidget::default();
        widget
            .ui
            .set_pending(String::from("/net/connman/iwd/0/3"), "connecting");
        let iwd_err = DbusActionResult {
            lane: DbusActionLane::Iwd,
            bus: DbusBus::System,
            operation: String::from("Network.Connect"),
            target: String::from("/net/connman/iwd/0/3"),
            error: Some(String::from(
                "D-Bus error: net.connman.iwd.Failed: Bad passphrase",
            )),
            reply: DbusActionReply::Unit,
        };
        assert!(widget.on_dbus_result(&iwd_err, &env, &mut ctx));
        assert!(!widget.ui.has_pending_ops());
        assert_eq!(widget.ui.last_error.as_deref(), Some("Bad passphrase"));

        let other = DbusActionResult {
            lane: DbusActionLane::BluetoothDevice,
            bus: DbusBus::System,
            operation: String::from("Connect"),
            target: String::from("/org/bluez/hci0/dev_1"),
            error: None,
            reply: DbusActionReply::Unit,
        };
        assert!(!widget.on_dbus_result(&other, &env, &mut ctx));
    }
}
