//! Modular MVU `Widget` trait, scoped `WidgetCtx`, `RuntimeBridge`, shared snapshots,
//! and cross-widget `HostAction` / `AppEvent` contracts.

use std::any::Any;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use waywi::compositor::hyprland::HyprlandClient;
use waywi::dbus::{
    DbusClient, DetectedNetworkStack, IwdSnapshot, LowMemoryEvent, NetworkdSnapshot,
    PowerProfileSnapshot, PrimaryWifiBackend,
};
use waywi::desktop::icons::XdgIconLookup;
use waywi::geometry::LogicalPx;
use waywi::image::AssetId;
use waywi::prelude::*;
use waywi::system::hardware::BatteryInfo;
use waywi::system::{
    CpuSnapshot, DiskMount, GpuSnapshot, LocalDateTime, MemorySnapshot, NetworkSnapshot,
    TimeFormat, UptimeSnapshot,
};

use crate::anim::AnimConfig;
use crate::asset::{AssetPinSet, PathAssetCache};
use crate::config::{MetricWidgetId, TomlDoc, WifiBackendPref};
use crate::layout::Viewport;
use crate::palette::{ColorPaletteId, ThemePalette};
use crate::settings::{QuickSettingTile, SettingEntry, SettingValue, ToolboxEntry};
use crate::sounds::{SoundCue, SoundEngine};
use crate::types::{ActiveToolBadge, BarHoverTarget, IpcAction, ThemeFonts, WorkspaceKey};

/// Object-safe bridge exposing all message-independent operations of `waywi::EffectCtx`
/// to widget crates without coupling them to the shell's root message type.
pub trait RuntimeBridge {
    fn quit(&mut self);
    fn trim_memory(&mut self);
    fn capabilities(&self) -> &Capabilities;
    fn outputs(&self) -> &[OutputInfo];
    fn memory_config(&self) -> &MemoryConfig;

    fn focus(&mut self, surface: SurfaceKey, element: ElementKey);
    fn blur(&mut self, surface: SurfaceKey);

    fn load_image(&mut self, path: &Path) -> Result<ImageAsset>;
    fn load_image_sized(&mut self, path: &Path, min_svg_px: u32) -> Result<ImageAsset>;
    fn load_image_bytes(&mut self, bytes: &[u8]) -> Result<ImageAsset>;
    fn load_image_bytes_sized(&mut self, bytes: &[u8], min_svg_px: u32) -> Result<ImageAsset>;
    fn load_image_static(&mut self, bytes: &'static [u8]) -> Result<ImageAsset>;
    fn load_image_static_sized(
        &mut self,
        bytes: &'static [u8],
        min_svg_px: u32,
    ) -> Result<ImageAsset>;
    fn load_raw_image(
        &mut self,
        width: u32,
        height: u32,
        rowstride: usize,
        format: RawPixelFormat,
        data: &[u8],
    ) -> Result<ImageAsset>;
    fn create_dynamic_image(
        &mut self,
        _width: u32,
        _height: u32,
        _rowstride: usize,
        _format: RawPixelFormat,
        _data: &[u8],
    ) -> Result<ImageAsset> {
        Err(Error::invalid_state(
            "dynamic images unsupported on this bridge",
        ))
    }
    fn update_dynamic_image(
        &mut self,
        _asset: ImageAsset,
        _width: u32,
        _height: u32,
        _rowstride: usize,
        _format: RawPixelFormat,
        _data: &[u8],
    ) -> Result<ImageAsset> {
        Err(Error::invalid_state(
            "dynamic images unsupported on this bridge",
        ))
    }
    fn update_dynamic_image_region(
        &mut self,
        _asset: ImageAsset,
        _rect: BufferRect,
        _rowstride: usize,
        _format: RawPixelFormat,
        _data: &[u8],
    ) -> Result<()> {
        Err(Error::invalid_state(
            "dynamic images unsupported on this bridge",
        ))
    }
    fn set_image_retention(&mut self, asset: ImageAsset, retention: AssetRetention) -> bool;
    fn evict_image_pixels(&mut self, asset: ImageAsset) -> bool;
    fn unload_image(&mut self, asset: ImageAsset) -> bool;

    fn audio(&self) -> Result<&waywi::audio::AudioClient>;
    fn player(&self) -> Result<&waywi::audio::AudioPlayer>;
    fn hyprland(&self) -> Result<&HyprlandClient>;
    fn dbus(&self) -> Result<&DbusClient>;
    fn pam(&self) -> Result<&waywi::pam::PamClient> {
        Err(Error::unsupported_capability(Capability::Pam))
    }

    fn set_backlight_percent(&mut self, device_name: &str, percent: f32) -> Result<()>;
    fn set_ddc_brightness(&mut self, _i2c_bus: u32, _percent: f32) {}
    fn set_output_power(&mut self, _output: Output, _mode: OutputPowerMode) -> Result<()> {
        Err(Error::unsupported_capability(Capability::OutputPower))
    }
    fn set_clipboard_text(&mut self, text: &str) -> Result<()>;
    fn set_clipboard_secret_text(&mut self, text: &str) -> Result<()>;
    fn set_clipboard(&mut self, offers: Vec<(String, Vec<u8>)>) -> Result<()>;
    fn set_clipboard_secret(&mut self, offers: Vec<(String, Vec<u8>)>) -> Result<()>;

    fn activate_toplevel(&mut self, id: waywi::wayland_ext::ForeignToplevelId) -> Result<()>;

    fn measure_text_cursor(
        &mut self,
        text: &str,
        font: &Font,
        font_size: LogicalPx,
        cursor_byte: usize,
    ) -> waywi::text::TextCursorMetrics;

    fn measure_text_width(&mut self, text: &str, font: &Font, font_size: LogicalPx) -> f32 {
        self.measure_text_cursor(text, font, font_size, text.len())
            .size
            .width
            .get()
    }
}

/// Deferred message-producing effect queued by a widget in its own local message type `M`.
pub enum WidgetEffect<M> {
    After {
        delay: Duration,
        msg: M,
    },
    LoadImageAsync {
        path: PathBuf,
        map: Box<dyn FnOnce(Result<ImageAsset>) -> M>,
    },
    SpawnBlocking {
        task: Box<dyn FnOnce() -> Box<dyn Any + Send> + Send>,
        map: Box<dyn FnOnce(Box<dyn Any + Send>) -> M>,
    },
    CaptureScreen {
        target: ScreencopyTarget,
        options: ScreencopyOptions,
        map: Box<dyn FnOnce(Result<ScreencopyFrame>) -> M>,
    },
    RequestActivationToken {
        app_id: Option<String>,
        map: Box<dyn FnOnce(Option<String>) -> M>,
    },
}

impl<M> fmt::Debug for WidgetEffect<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::After { delay, .. } => f.debug_struct("After").field("delay", delay).finish(),
            Self::LoadImageAsync { path, .. } => f
                .debug_struct("LoadImageAsync")
                .field("path", path)
                .finish(),
            Self::SpawnBlocking { .. } => f.write_str("SpawnBlocking(..)"),
            Self::CaptureScreen {
                target, options, ..
            } => f
                .debug_struct("CaptureScreen")
                .field("target", target)
                .field("options", options)
                .finish(),
            Self::RequestActivationToken { app_id, .. } => f
                .debug_struct("RequestActivationToken")
                .field("app_id", app_id)
                .finish(),
        }
    }
}

/// Scoped effect & service context passed into widget lifecycle hooks.
pub struct WidgetCtx<'a, M> {
    bridge: &'a mut dyn RuntimeBridge,
    sounds: &'a mut SoundEngine,
    sounds_muted: bool,
    icon_lookup: &'a mut XdgIconLookup,
    asset_cache: &'a mut PathAssetCache,
    deferred: Vec<WidgetEffect<M>>,
    actions: Vec<HostAction>,
}

impl<M> fmt::Debug for WidgetCtx<'_, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WidgetCtx")
            .field("deferred_len", &self.deferred.len())
            .field("actions_len", &self.actions.len())
            .finish_non_exhaustive()
    }
}

impl<'a, M: 'static> WidgetCtx<'a, M> {
    pub fn new(
        bridge: &'a mut dyn RuntimeBridge,
        sounds: &'a mut SoundEngine,
        sounds_muted: bool,
        icon_lookup: &'a mut XdgIconLookup,
        asset_cache: &'a mut PathAssetCache,
    ) -> Self {
        Self {
            bridge,
            sounds,
            sounds_muted,
            icon_lookup,
            asset_cache,
            deferred: Vec::new(),
            actions: Vec::new(),
        }
    }

    pub fn bridge(&self) -> &dyn RuntimeBridge {
        self.bridge
    }

    pub fn bridge_mut(&mut self) -> &mut dyn RuntimeBridge {
        self.bridge
    }

    pub fn icons_mut(&mut self) -> &mut XdgIconLookup {
        self.icon_lookup
    }

    pub fn asset_cache_mut(&mut self) -> &mut PathAssetCache {
        self.asset_cache
    }

    pub fn sounds_mut(&mut self) -> &mut SoundEngine {
        self.sounds
    }

    /// Mutable access to bridge, icon lookup, and asset cache simultaneously (avoids split-borrow friction).
    pub fn asset_tools_mut(
        &mut self,
    ) -> (
        &mut dyn RuntimeBridge,
        &mut XdgIconLookup,
        &mut PathAssetCache,
    ) {
        (self.bridge, self.icon_lookup, self.asset_cache)
    }

    /// Mutable access to bridge, icon lookup, asset cache, and sound engine simultaneously.
    pub fn all_services_mut(
        &mut self,
    ) -> (
        &mut dyn RuntimeBridge,
        &mut XdgIconLookup,
        &mut PathAssetCache,
        &mut SoundEngine,
    ) {
        (self.bridge, self.icon_lookup, self.asset_cache, self.sounds)
    }

    #[must_use]
    pub const fn sounds_muted(&self) -> bool {
        self.sounds_muted
    }

    pub fn play_sound(&mut self, cue: SoundCue) {
        self.sounds.play(cue, self.sounds_muted, self.bridge);
    }

    pub fn play_sound_unmuted(&mut self, cue: SoundCue) {
        self.sounds.play(cue, false, self.bridge);
    }

    pub fn after(&mut self, delay: Duration, msg: M) {
        self.deferred.push(WidgetEffect::After { delay, msg });
    }

    pub fn load_image_async(
        &mut self,
        path: impl Into<PathBuf>,
        map: impl FnOnce(Result<ImageAsset>) -> M + 'static,
    ) {
        self.deferred.push(WidgetEffect::LoadImageAsync {
            path: path.into(),
            map: Box::new(map),
        });
    }

    pub fn spawn_blocking<T, F, G>(&mut self, task: F, map: G)
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        G: FnOnce(T) -> M + 'static,
    {
        self.deferred.push(WidgetEffect::SpawnBlocking {
            task: Box::new(move || Box::new(task()) as Box<dyn Any + Send>),
            map: Box::new(move |boxed| {
                let value = *boxed
                    .downcast::<T>()
                    .expect("spawn_blocking downcast type matches producer");
                map(value)
            }),
        });
    }

    pub fn capture_screen(
        &mut self,
        target: ScreencopyTarget,
        options: ScreencopyOptions,
        map: impl FnOnce(Result<ScreencopyFrame>) -> M + 'static,
    ) {
        self.deferred.push(WidgetEffect::CaptureScreen {
            target,
            options,
            map: Box::new(map),
        });
    }

    pub fn request_activation_token(
        &mut self,
        app_id: Option<String>,
        map: impl FnOnce(Option<String>) -> M + 'static,
    ) {
        self.deferred.push(WidgetEffect::RequestActivationToken {
            app_id,
            map: Box::new(map),
        });
    }

    pub fn emit_action(&mut self, action: HostAction) {
        self.actions.push(action);
    }

    pub fn emit_event(&mut self, event: AppEvent) {
        self.actions.push(HostAction::Emit(event));
    }

    pub fn close_other_overlays(&mut self, keep: &'static str) {
        self.actions.push(HostAction::CloseOtherOverlays { keep });
    }

    pub fn close_other_screen_tools(&mut self, keep: &'static str) {
        self.actions
            .push(HostAction::CloseOtherScreenTools { keep });
    }

    pub fn save_config(&mut self) {
        self.actions.push(HostAction::SaveConfig);
    }

    pub fn pin_asset(&mut self, id: AssetId) {
        self.actions.push(HostAction::PinAsset(id));
    }

    pub fn unpin_asset(&mut self, id: AssetId) {
        self.actions.push(HostAction::UnpinAsset(id));
    }

    pub fn into_parts(self) -> (Vec<WidgetEffect<M>>, Vec<HostAction>) {
        (self.deferred, self.actions)
    }
}

/// Centralized read-only snapshots owned by the shell and exposed via [`HostEnv`].
#[derive(Debug, Clone)]
pub struct SharedSnapshots {
    pub workspaces: Vec<WorkspaceInfo>,
    pub active_ws_id: i32,
    pub prev_ws_id: i32,
    pub active_special: Option<String>,
    pub active_client: Option<ClientInfo>,
    pub hypr_version: Option<waywi::compositor::hyprland::HyprlandVersion>,

    pub audio: Option<Arc<AudioSnapshot>>,
    pub has_active_mpris_playing: bool,

    pub cpu: Option<CpuSnapshot>,
    pub cpu_temp_celsius: Option<f32>,
    pub cpu_power_watts: Option<f32>,
    pub gpu: Option<GpuSnapshot>,
    pub memory: Option<MemorySnapshot>,
    pub network: Option<NetworkSnapshot>,
    pub batteries: Vec<BatteryInfo>,
    pub disk_mounts: Vec<DiskMount>,
    pub uptime: Option<UptimeSnapshot>,
    pub now: LocalDateTime,

    pub net_stack: DetectedNetworkStack,
    pub wifi_backend_pref: WifiBackendPref,
    pub wifi_allow_iwd: bool,
    pub wifi_allow_nm: bool,
    pub nm: Option<NetworkManagerSnapshot>,
    pub iwd: IwdSnapshot,
    pub networkd: Option<NetworkdSnapshot>,
    pub bluetooth: BluetoothSnapshot,
    pub udisks: UDisksSnapshot,
    pub power_profiles: Option<PowerProfileSnapshot>,
    pub portal_settings: PortalSettingsSnapshot,

    pub desktop_entries: Arc<[DesktopEntry]>,
    pub desktop_entries_loaded: bool,
}

impl Default for SharedSnapshots {
    fn default() -> Self {
        Self {
            workspaces: Vec::new(),
            active_ws_id: 1,
            prev_ws_id: 1,
            active_special: None,
            active_client: None,
            hypr_version: None,
            audio: None,
            has_active_mpris_playing: false,
            cpu: None,
            cpu_temp_celsius: None,
            cpu_power_watts: None,
            gpu: None,
            memory: None,
            network: None,
            batteries: Vec::new(),
            disk_mounts: Vec::new(),
            uptime: None,
            now: LocalDateTime::from_system_time(SystemTime::now()),
            net_stack: DetectedNetworkStack::default(),
            wifi_backend_pref: WifiBackendPref::Auto,
            wifi_allow_iwd: true,
            wifi_allow_nm: true,
            nm: None,
            iwd: IwdSnapshot::default(),
            networkd: None,
            bluetooth: BluetoothSnapshot::default(),
            udisks: UDisksSnapshot::default(),
            power_profiles: None,
            portal_settings: PortalSettingsSnapshot::default(),
            desktop_entries: Arc::from([]),
            desktop_entries_loaded: false,
        }
    }
}

impl SharedSnapshots {
    /// Resolves the canonical key for the currently focused Hyprland workspace.
    #[must_use]
    pub fn active_workspace_key(&self) -> WorkspaceKey {
        if let Some(ref sp) = self.active_special
            && !sp.trim().is_empty()
        {
            return WorkspaceKey::Special(sp.clone());
        }
        if let Some(ws) = self.workspaces.iter().find(|w| w.is_named() && w.focused) {
            return WorkspaceKey::Named(ws.name.clone());
        }
        WorkspaceKey::Numbered(self.active_ws_id.max(1))
    }

    /// Resolves the active Wi-Fi D-Bus backend honoring user preference (`[wifi] backend`),
    /// live D-Bus service ownership, and compile-time backend features.
    #[must_use]
    pub const fn effective_wifi_backend(&self) -> PrimaryWifiBackend {
        self.wifi_backend_pref.resolve(
            self.net_stack.iwd_running && self.wifi_allow_iwd,
            self.net_stack.nm_running && self.wifi_allow_nm,
        )
    }

    /// True when any uncorked, unmuted audio playback stream or playing MPRIS session is active.
    #[must_use]
    pub fn has_active_audio_output(&self) -> bool {
        self.has_active_mpris_playing
            || self
                .audio
                .as_ref()
                .is_some_and(|a| a.playback_streams().any(|s| !s.corked && !s.volume.muted))
    }
}

/// System-wide event broadcast from the shell's shared runtime subscriptions.
#[non_exhaustive]
#[derive(Debug)]
pub enum SystemEvent<'a> {
    Hyprland(&'a HyprlandEvent),
    AudioUpdated(&'a Arc<AudioSnapshot>),
    CpuSampled(&'a CpuSnapshot),
    GpuSampled(&'a GpuSnapshot),
    MemorySampled(&'a MemorySnapshot),
    NetworkSampled(&'a NetworkSnapshot),
    BatterySampled(&'a [BatteryInfo]),
    DiskMountsUpdated(&'a [DiskMount]),
    NetworkManagerUpdated(&'a NetworkManagerSnapshot),
    IwdUpdated(&'a IwdSnapshot),
    NetworkdUpdated(&'a NetworkdSnapshot),
    BluetoothUpdated(&'a BluetoothSnapshot),
    UDisksUpdated(&'a UDisksSnapshot),
    PowerProfilesUpdated(&'a PowerProfileSnapshot),
    TimeTick(SystemTime),
    UptimeSampled(&'a UptimeSnapshot),
    LowMemory(&'a LowMemoryEvent),
    UserIdle(&'a IdleEvent),
}

/// Synthetic desktop notification request emitted by another widget (e.g., Bluetooth pairing).
#[derive(Debug, Clone)]
pub struct SyntheticNotification {
    pub tag: String,
    pub app_name: String,
    pub app_icon: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<(String, String)>,
    pub urgency: NotificationUrgency,
}

/// Cross-widget application event broadcast via the shell.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub enum AppEvent {
    NotificationReceived,
    NotificationModeChanged {
        mutes_sounds: bool,
    },
    PushSyntheticNotification(Box<SyntheticNotification>),
    BluetoothAgentDecision {
        request_id: u64,
        accept: bool,
    },
    ColorPicked {
        color: Color,
        formatted: String,
    },
    WorkspaceChanged {
        prev: WorkspaceKey,
        current: WorkspaceKey,
    },
    ActiveClientChanged,
    DesktopEntriesLoaded,
    PaletteChanged(ColorPaletteId),
    SharePickerRequestFile(String),
    ClockMenuToggleRequested,
    ActiveToolBadgeClicked,
    /// Broadcast by the shell when a top-bar widget visibility flag (`widgets.show_*`) changes.
    WidgetVisibilityChanged {
        key: &'static str,
        visible: bool,
    },
    /// Broadcast when the native `ext-session-lock-v1` lockscreen unlocks so background
    /// surfaces (such as the desktop wallpaper) can repaint cleanly.
    SessionUnlocked,
}

/// Action emitted by a widget back to the shell glue.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub enum HostAction {
    CloseOtherOverlays {
        keep: &'static str,
    },
    CloseOtherScreenTools {
        keep: &'static str,
    },
    Emit(AppEvent),
    SetCaffeine(bool),
    ToggleCaffeine,
    SetBarHover(BarHoverTarget),
    ClearBarHover(BarHoverTarget),
    SetBarHoverAnchorX(f32),
    PinAsset(AssetId),
    UnpinAsset(AssetId),
    SaveConfig,
    ResetAllConfig,
    ApplySetting {
        key: String,
        value: SettingValue,
    },
    TriggerQuickTile {
        tile_id: &'static str,
        button: MouseButton,
    },
    DispatchIpc {
        target: String,
        action: IpcAction,
        args: String,
    },
    RequestDesktopEntries,
    RequestDiskMountsRefresh,
    UpdateMprisPlaying(bool),
    UpdateClockAlt(bool),
    UpdateTrayCount(usize),
    UpdateSharePickerStatus {
        active: bool,
        popup_open: bool,
    },
    UpdateActiveToolBadge(Option<ActiveToolBadge>),
    UpdateClockSlidePinned(bool),
    UpdatePalette(ColorPaletteId),
    UpdateFonts {
        ui_family: String,
        mono_family: String,
    },
    UpdateAnimConfig(AnimConfig),
    RequestSharePickerToggle {
        anchor_x: f32,
    },
    RequestWifiPopupOpen,
    RequestBluetoothPopupOpen,
}

/// Read-only environment view passed into widget hooks.
#[derive(Debug)]
pub struct HostEnv<'a> {
    pub viewport: Viewport,
    pub palette: &'static ThemePalette,
    pub fonts: &'a ThemeFonts,
    pub anim: AnimConfig,
    pub snapshots: &'a SharedSnapshots,
    pub pinned_assets: &'a AssetPinSet,
    pub asset_cache: &'a PathAssetCache,
    pub startup_hydrated: bool,
    pub bar_occluded: bool,
    pub has_open_bar_popup: bool,
    pub caffeine_active: bool,
    pub clock_24h: bool,
    pub clock_alt: bool,
    pub clock_slide_pinned: bool,
    pub tray_count: usize,
    pub hovered_bar: BarHoverTarget,
    pub hover_anchor_x: Option<f32>,
    pub last_picked_color: Option<Color>,
    pub active_tool_badge: Option<ActiveToolBadge>,
    pub share_picker_active: bool,
    pub share_picker_popup_open: bool,
    pub show_mpris: bool,
    pub quick_tiles: &'a [QuickSettingTile],
    pub toolbox_entries: &'a [ToolboxEntry],
    pub settings_entries: &'a [SettingEntry],
}

impl HostEnv<'_> {
    #[must_use]
    pub const fn time_format(&self) -> TimeFormat {
        if self.clock_24h {
            TimeFormat::H24
        } else {
            TimeFormat::H12
        }
    }

    #[must_use]
    pub fn is_asset_pinned(&self, id: AssetId) -> bool {
        self.pinned_assets.is_pinned(id)
    }

    #[must_use]
    pub fn is_hovered(&self, target: BarHoverTarget) -> bool {
        self.hovered_bar == target
    }

    /// Active global corner-edge radii (`0px` in Sharp mode, gentle subtle radii in Rounded mode).
    #[must_use]
    pub fn radii(&self) -> crate::palette::EdgeRadii {
        crate::palette::current_edge_radii()
    }
}

/// Uniform MVU contract implemented by every modular widget crate.
pub trait Widget: Sized + 'static {
    type Msg: Clone + 'static;

    const ID: &'static str;

    fn init(doc: &TomlDoc, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self;

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>);

    /// Deferred post-first-frame initialization (heavy icon decode, sprite load, etc.).
    fn on_hydrate(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {}

    /// Handles broadcast system telemetry/compositor/D-Bus snapshots from the shell.
    fn on_system_event(
        &mut self,
        _ev: &SystemEvent<'_>,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
    }

    /// Handles cross-widget application events from the shell event bus.
    fn on_app_event(
        &mut self,
        _ev: &AppEvent,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
    }

    /// Handles asynchronous D-Bus lane results; returns `true` when consumed.
    fn on_dbus_result(
        &mut self,
        _res: &DbusActionResult,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        false
    }

    /// Handles an external IPC command targeted at this widget; returns `true` if handled.
    fn on_ipc(
        &mut self,
        _target: &str,
        _action: IpcAction,
        _args: &str,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        false
    }

    /// Widget-owned runtime subscriptions (mapped into shell messages automatically).
    fn subscriptions(&self, _env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        Subscriptions::none()
    }

    /// Optional top-bar element contributed by this widget.
    fn bar_view(&self, _env: &HostEnv<'_>) -> Option<Element<Self::Msg>> {
        None
    }

    /// Optional right-bar monitoring metric cell (shared by both main bar and expandable drawer).
    fn right_metric(
        &self,
        _id: MetricWidgetId,
        _env: &HostEnv<'_>,
        _fixed_width: Option<f32>,
    ) -> Option<Element<Self::Msg>> {
        None
    }

    /// Optional overlay, popup, dialog, screen-tool, or desktop surfaces.
    fn surfaces(&self, _env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        Surfaces::none()
    }

    /// Optional hover tooltip text for a top-bar target owned by this widget.
    fn tooltip(&self, _target: BarHoverTarget, _env: &HostEnv<'_>) -> Option<String> {
        None
    }

    /// Whether this widget has an active VSync UI animation needing `Animation::frames`.
    fn is_animating(&self) -> bool {
        false
    }

    /// Advances active VSync UI animations to `now`.
    fn advance_animation(
        &mut self,
        _now: Instant,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
    }

    /// True while a popup, dialog, or fullscreen overlay owned by this widget is open.
    fn is_overlay_open(&self) -> bool {
        false
    }

    /// True while an opaque fullscreen tool owned by this widget completely occludes the bar.
    fn is_opaque_fullscreen(&self) -> bool {
        false
    }

    /// Closes any open popup/overlay/dialog owned by this widget, reclaiming transient assets.
    fn close_overlay(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {}

    /// Closes this widget's overlay only when it conflicts with `requester` (`None` = explicit
    /// `close all`). Defaults to [`Self::close_overlay`].
    fn close_if_conflicting(
        &mut self,
        _requester: Option<&str>,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.close_overlay(env, ctx);
    }

    /// Closes only competing fullscreen screen tools that conflict with `requester`
    /// (preserving bar popups and compatible tools such as Zoom/Annotate during Screenshot).
    fn close_screen_tool(
        &mut self,
        _requester: &str,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
    }

    /// Returns `true` when handling `msg` may visually alter the top bar (enables smart memoization).
    fn affects_bar(&self, _msg: &Self::Msg) -> bool {
        true
    }

    /// Quick Settings tiles contributed to `widget-quick-menu`.
    fn quick_settings_tiles(&self, _env: &HostEnv<'_>) -> Vec<QuickSettingTile> {
        Vec::new()
    }

    /// Handles a Quick Settings tile click; returns `true` when consumed.
    fn on_quick_tile(
        &mut self,
        _tile_id: &str,
        _button: MouseButton,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        false
    }

    /// Optional Toolbox launcher entry contributed by screen-tool widgets.
    fn toolbox_entry(&self) -> Option<ToolboxEntry> {
        None
    }

    /// Settings rows contributed to the Quick Menu Settings drawer.
    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        Vec::new()
    }

    /// Applies a settings mutation from Quick Menu Settings; returns `true` when handled.
    fn apply_setting(
        &mut self,
        _key: &str,
        _value: &SettingValue,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        false
    }

    /// Applies updated configuration from `config.toml` (startup or live hot-reload).
    fn load_config(
        &mut self,
        _doc: &TomlDoc,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
    }

    /// Writes this widget's persistent settings into `doc`.
    fn write_config(&self, _doc: &mut TomlDoc) {}

    /// Resets this widget's persistent settings back to defaults.
    fn reset_config(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {}
}
