//! Core shell `Application` implementation, shared runtime subscriptions, config hot-reload,
//! and cross-widget `HostAction` / `AppEvent` coordination.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sina_core::anim::{
    AnimConfig, DRAWER_ANIM_DURATION, RevealAnim, set_animations_enabled, set_popup_anim_ms,
    set_reduced_motion,
};
use sina_core::asset::{AssetPinSet, PathAssetCache};
use sina_core::config::{
    MemoryProfile, MetricPlacement, MetricSlot, MetricWidgetId, RendererMode, TomlDoc,
    WifiBackendPref, default_metric_slots, format_metric_slots, parse_and_normalize_metric_slots,
};
use sina_core::layout::Viewport;
use sina_core::palette::{
    ColorPaletteId, ColorSchemePreference, DEFAULT_ROUNDED_STRENGTH, DEFAULT_SHADOW_STRENGTH,
    EdgeStyle, PaletteRole, ResolvedColorScheme, ThemePalette, set_edge_style,
    set_rounded_strength, set_shadow_strength, set_theme_is_light,
};
use sina_core::settings::{
    QuickSettingTile, SettingControl, SettingEntry, SettingValue, SettingsSection, ToolboxEntry,
};
use sina_core::sounds::{SoundConfig, SoundCue, SoundEngine};
use sina_core::types::{
    ActiveToolBadge, BarHoverTarget, DEFAULT_FONT_MONO, DEFAULT_FONT_UI, IpcAction, ThemeFonts,
    resolve_next,
};
use sina_core::widget::{AppEvent, HostAction, HostEnv, SharedSnapshots, SystemEvent};
use waywi::dbus::{
    DbusNameOwnerEvent, IwdSnapshot, LowMemoryEvent, LowMemorySeverity, NetworkdSnapshot,
    PortalReducedMotion, PowerProfileSnapshot,
};
use waywi::desktop::icons::XdgIconLookup;
use waywi::desktop::spawn_detached;
use waywi::prelude::*;
use waywi::system::hardware::BatteryInfo;
use waywi::system::{
    CpuSnapshot, DiskMount, DiskSnapshot, GpuSnapshot, LocalDateTime, MemorySnapshot,
    NetworkSnapshot, TimeSnapshot, UptimeSnapshot,
};

use crate::bar::{build_bar_tooltip, build_main_panel};
use crate::bridge::ShellBridge;
use crate::ipc::{CONTROL_SOCKET_NAME, parse_ipc_command};
use crate::registry::{DispatchServices, WidgetMsg, WidgetRegistry};

const DESKTOP_RESCAN_DEBOUNCE: Duration = Duration::from_millis(250);
const DESKTOP_RESCAN_MIN_INTERVAL: Duration = Duration::from_secs(2);

/// Shell-level configuration persisted in `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellConfig {
    pub renderer: RendererMode,
    pub memory_profile: MemoryProfile,
    pub palette: ColorPaletteId,
    pub color_scheme: ColorSchemePreference,
    pub edge_style: EdgeStyle,
    pub rounded_strength: u8,
    pub shadow_strength: u8,
    pub font_ui: String,
    pub font_mono: String,
    pub anim: AnimConfig,
    pub idle_trim_secs: u16,
    pub telemetry_interval_secs: u8,
    pub disk_interval_secs: u16,
    pub battery_poll_secs: u16,
    pub wifi_backend: WifiBackendPref,
    pub sound: SoundConfig,
    pub show_logo: bool,
    pub show_sysinfo: bool,
    pub show_workspaces: bool,
    pub show_window_info: bool,
    pub show_notifications: bool,
    pub show_privacy: bool,
    pub show_mpris: bool,
    pub show_clipboard: bool,
    pub show_tray: bool,
    pub show_visualizer: bool,
    pub right_metrics: [MetricSlot; 9],
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            renderer: RendererMode::Software,
            memory_profile: MemoryProfile::Balanced,
            palette: ColorPaletteId::CatppuccinMocha,
            color_scheme: ColorSchemePreference::System,
            edge_style: EdgeStyle::Sharp,
            rounded_strength: DEFAULT_ROUNDED_STRENGTH,
            shadow_strength: DEFAULT_SHADOW_STRENGTH,
            font_ui: String::from(DEFAULT_FONT_UI),
            font_mono: String::from(DEFAULT_FONT_MONO),
            anim: AnimConfig::default(),
            idle_trim_secs: 120,
            telemetry_interval_secs: 1,
            disk_interval_secs: 30,
            battery_poll_secs: 2,
            wifi_backend: WifiBackendPref::Auto,
            sound: SoundConfig::default(),
            show_logo: true,
            show_sysinfo: true,
            show_workspaces: true,
            show_window_info: true,
            show_notifications: true,
            show_privacy: true,
            show_mpris: true,
            show_clipboard: true,
            show_tray: true,
            show_visualizer: true,
            right_metrics: default_metric_slots(),
        }
    }
}

impl ShellConfig {
    #[must_use]
    pub fn from_doc(doc: &TomlDoc) -> Self {
        let mut cfg = Self::default();
        if let Some(s) = doc.get_str("general", "renderer")
            && let Some(m) = RendererMode::parse(s)
        {
            cfg.renderer = m;
        }
        if let Some(s) = doc.get_str("general", "memory_profile")
            && let Some(p) = MemoryProfile::parse(s)
        {
            cfg.memory_profile = p;
        }
        if let Some(b) = doc.get_bool("general", "respect_reduced_motion") {
            cfg.anim.respect_reduced_motion = b;
        }
        if let Some(b) = doc.get_bool("general", "animations_enabled") {
            cfg.anim.animations_enabled = b;
        }
        if let Some(ms) = doc.get_u16_clamped("general", "popup_anim_ms", 80, 400) {
            cfg.anim.popup_anim_ms = ms;
        }
        if let Some(n) = doc.get_i64("general", "idle_trim_secs") {
            cfg.idle_trim_secs = if n <= 0 {
                0
            } else {
                u16::try_from(n.clamp(30, 600)).unwrap_or(120)
            };
        }
        if let Some(s) = doc.get_str("theme", "palette")
            && let Some(p) = ColorPaletteId::parse(s)
        {
            cfg.palette = p;
        }
        if let Some(s) = doc.get_str("theme", "color_scheme")
            && let Some(cs) = ColorSchemePreference::parse(s)
        {
            cfg.color_scheme = cs;
        }
        if let Some(s) = doc.get_str("theme", "edge_style")
            && let Some(e) = EdgeStyle::parse(s)
        {
            cfg.edge_style = e;
        }
        if let Some(v) = doc.get_u8_clamped("theme", "rounded_strength", 25, 200) {
            cfg.rounded_strength = v;
        }
        if let Some(v) = doc.get_u8_clamped("theme", "shadow_strength", 0, 100) {
            cfg.shadow_strength = v;
        }
        if let Some(s) = doc.get_str("bar", "font_ui")
            && !s.trim().is_empty()
        {
            cfg.font_ui = s.trim().to_owned();
        }
        if let Some(s) = doc.get_str("bar", "font_mono")
            && !s.trim().is_empty()
        {
            cfg.font_mono = s.trim().to_owned();
        }
        if let Some(n) = doc.get_u8_clamped("telemetry", "telemetry_interval_secs", 1, 10) {
            cfg.telemetry_interval_secs = n;
        }
        if let Some(n) = doc.get_u16_clamped("telemetry", "disk_interval_secs", 10, 120) {
            cfg.disk_interval_secs = n;
        }
        if let Some(b) = doc.get_bool("audio", "xdg_sounds_enabled") {
            cfg.sound.xdg_sounds_enabled = b;
        }
        if let Some(b) = doc.get_bool("audio", "ui_feedback_sounds") {
            cfg.sound.ui_feedback_sounds = b;
        }
        if let Some(b) = doc.get_bool("audio", "notification_sounds") {
            cfg.sound.notification_sounds = b;
        }
        if let Some(n) = doc.get_u16_clamped("audio", "sound_volume_pct", 10, 150) {
            cfg.sound.sound_volume_pct = n;
        }
        if let Some(b) = doc.get_bool("widgets", "show_logo") {
            cfg.show_logo = b;
        }
        if let Some(b) = doc.get_bool("widgets", "show_sysinfo") {
            cfg.show_sysinfo = b;
        }
        if let Some(b) = doc.get_bool("widgets", "show_workspaces") {
            cfg.show_workspaces = b;
        }
        if let Some(b) = doc.get_bool("widgets", "show_window_info") {
            cfg.show_window_info = b;
        }
        if let Some(b) = doc.get_bool("widgets", "show_notifications") {
            cfg.show_notifications = b;
        }
        if let Some(b) = doc.get_bool("widgets", "show_privacy") {
            cfg.show_privacy = b;
        }
        if let Some(b) = doc.get_bool("widgets", "show_mpris") {
            cfg.show_mpris = b;
        }
        if let Some(b) = doc.get_bool("widgets", "show_clipboard") {
            cfg.show_clipboard = b;
        }
        if let Some(b) = doc.get_bool("widgets", "show_tray") {
            cfg.show_tray = b;
        }
        if let Some(b) = doc.get_bool("widgets", "show_visualizer") {
            cfg.show_visualizer = b;
        }
        if let Some(secs) = doc.get_u16_clamped("battery", "poll_interval_secs", 1, 30) {
            cfg.battery_poll_secs = secs;
        }
        if let Some(s) = doc.get_str("wifi", "backend")
            && let Some(pref) = WifiBackendPref::parse(s)
        {
            cfg.wifi_backend = pref;
        }
        if let Some(spec) = doc.get_str("widgets", "right_metrics") {
            cfg.right_metrics = parse_and_normalize_metric_slots(spec);
        }
        cfg
    }

    pub fn write_to_doc(&self, doc: &mut TomlDoc) {
        doc.set_str("general", "renderer", self.renderer.as_str());
        doc.set_str("general", "memory_profile", self.memory_profile.as_str());
        doc.set_bool(
            "general",
            "respect_reduced_motion",
            self.anim.respect_reduced_motion,
        );
        doc.set_bool(
            "general",
            "animations_enabled",
            self.anim.animations_enabled,
        );
        doc.set_int(
            "general",
            "popup_anim_ms",
            i64::from(self.anim.popup_anim_ms),
        );
        doc.set_int("general", "idle_trim_secs", i64::from(self.idle_trim_secs));

        doc.set_str("theme", "palette", self.palette.as_str());
        doc.set_str("theme", "color_scheme", self.color_scheme.as_str());
        doc.set_str("theme", "edge_style", self.edge_style.as_str());
        doc.set_int(
            "theme",
            "rounded_strength",
            i64::from(self.rounded_strength),
        );
        doc.set_int("theme", "shadow_strength", i64::from(self.shadow_strength));
        doc.set_str("bar", "font_ui", self.font_ui.clone());
        doc.set_str("bar", "font_mono", self.font_mono.clone());

        doc.set_int(
            "telemetry",
            "telemetry_interval_secs",
            i64::from(self.telemetry_interval_secs),
        );
        doc.set_int(
            "telemetry",
            "disk_interval_secs",
            i64::from(self.disk_interval_secs),
        );

        doc.set_bool("audio", "xdg_sounds_enabled", self.sound.xdg_sounds_enabled);
        doc.set_bool("audio", "ui_feedback_sounds", self.sound.ui_feedback_sounds);
        doc.set_bool(
            "audio",
            "notification_sounds",
            self.sound.notification_sounds,
        );
        doc.set_int(
            "audio",
            "sound_volume_pct",
            i64::from(self.sound.sound_volume_pct),
        );

        doc.set_bool("widgets", "show_logo", self.show_logo);
        doc.set_bool("widgets", "show_sysinfo", self.show_sysinfo);
        doc.set_bool("widgets", "show_workspaces", self.show_workspaces);
        doc.set_bool("widgets", "show_window_info", self.show_window_info);
        doc.set_bool("widgets", "show_notifications", self.show_notifications);
        doc.set_bool("widgets", "show_privacy", self.show_privacy);
        doc.set_bool("widgets", "show_mpris", self.show_mpris);
        doc.set_bool("widgets", "show_clipboard", self.show_clipboard);
        doc.set_bool("widgets", "show_tray", self.show_tray);
        doc.set_bool("widgets", "show_visualizer", self.show_visualizer);
        doc.set_str(
            "widgets",
            "right_metrics",
            format_metric_slots(&self.right_metrics),
        );
    }

    pub fn cycle_metric_placement(&mut self, id: MetricWidgetId) -> MetricPlacement {
        if let Some(slot) = self.right_metrics.iter_mut().find(|s| s.id == id) {
            slot.placement = slot.placement.cycle_next();
            return slot.placement;
        }
        id.default_placement()
    }

    pub fn move_metric(&mut self, id: MetricWidgetId, delta: i32) -> bool {
        let Some(pos) = self.right_metrics.iter().position(|s| s.id == id) else {
            return false;
        };
        if delta < 0 && pos > 0 {
            self.right_metrics.swap(pos, pos - 1);
            true
        } else if delta > 0 && pos + 1 < self.right_metrics.len() {
            self.right_metrics.swap(pos, pos + 1);
            true
        } else {
            false
        }
    }
}

/// Top-level message type handled by [`SinaDesktopWidget`].
#[derive(Debug, Clone)]
pub enum ShellMsg {
    Noop,
    StartupHydrate,
    AnimationFrame(Instant),
    Widget(WidgetMsg),
    BarHover(BarHoverTarget),
    BarLeave(BarHoverTarget),
    BarHoverAnchorX(f32),
    DrawerTimeoutCheck,
    IpcControl {
        target: String,
        action: IpcAction,
        args: String,
    },
    SharePickerRequestFile(String),
    ConfigFileChanged(FileWatchEvent),
    HyprEvent(Box<HyprlandEvent>),
    DbusActionOutcome(Box<DbusActionResult>),
    AudioUpdated(Arc<AudioSnapshot>),
    CpuSampled(CpuSnapshot),
    GpuSampled(GpuSnapshot),
    SensorsSampled(Vec<waywi::system::hardware::ThermalSensor>),
    UptimeSampled(UptimeSnapshot),
    MemorySampled(MemorySnapshot),
    DiskSampled(DiskSnapshot),
    DiskMountsLoaded(Vec<DiskMount>),
    NetworkSampled(NetworkSnapshot),
    BatterySampled(Vec<BatteryInfo>),
    NetworkStackNameOwner(DbusNameOwnerEvent),
    NetworkManagerUpdated(Box<NetworkManagerSnapshot>),
    IwdUpdated(Box<IwdSnapshot>),
    NetworkdUpdated(Box<NetworkdSnapshot>),
    BluetoothUpdated(Box<BluetoothSnapshot>),
    UDisksUpdated(Box<UDisksSnapshot>),
    PowerProfilesUpdated(Box<PowerProfileSnapshot>),
    TimeTick(TimeSnapshot),
    PortalSettingsUpdated(PortalSettingsSnapshot),
    LowMemoryWarning(LowMemoryEvent),
    UserIdle(IdleEvent),
    SoundAssetsPreloaded(Vec<(String, Option<SoundAsset>)>),
    DesktopEntriesChanged(FileWatchEvent),
    RescanDesktopEntries,
    DesktopEntriesLoaded(Arc<[DesktopEntry]>),
}

/// Cached fixed-capacity right-bar vs drawer metric placement (zero per-frame allocations).
#[derive(Debug, Clone, Copy)]
struct CachedRightMetrics {
    bar: [MetricWidgetId; 9],
    bar_len: usize,
    drawer: [MetricWidgetId; 9],
    drawer_len: usize,
}

impl Default for CachedRightMetrics {
    fn default() -> Self {
        Self {
            bar: [MetricWidgetId::Cpu; 9],
            bar_len: 0,
            drawer: [MetricWidgetId::Cpu; 9],
            drawer_len: 0,
        }
    }
}

/// Complete shell state wrapping the modular [`WidgetRegistry`] and shared runtime snapshots.
#[derive(Debug)]
pub struct ShellState {
    pub config: ShellConfig,
    pub config_path: PathBuf,
    pub last_config_doc: TomlDoc,
    pub viewport: Viewport,
    pub fonts: ThemeFonts,
    pub snapshots: SharedSnapshots,
    pub sounds: SoundEngine,
    pub sounds_muted: bool,
    pub icon_lookup: XdgIconLookup,
    pub asset_cache: PathAssetCache,
    pub pinned_assets: AssetPinSet,
    pub startup_hydrated: bool,
    pub bar_view_epoch: u64,
    pub caffeine_active: bool,
    pub clock_alt: bool,
    pub clock_slide_pinned: bool,
    pub tray_count: usize,
    pub hovered_bar: BarHoverTarget,
    pub hover_anchor_x: Option<f32>,
    pub last_picked_color: Option<Color>,
    pub active_tool_badge: Option<ActiveToolBadge>,
    pub share_picker_active: bool,
    pub share_picker_popup_open: bool,
    pub drawer_anim: RevealAnim,
    pub drawer_leave_deadline: Option<Instant>,
    pub desktop_entry_dirs: Vec<PathBuf>,
    pub desktop_scan_in_flight: bool,
    pub desktop_rescan_pending: bool,
    pub desktop_rescan_queued: bool,
    pub desktop_last_scan_at: Option<Instant>,
    pub disk_mounts_refresh_in_flight: bool,
    cached_metrics: CachedRightMetrics,
    pub widgets: WidgetRegistry,
}

impl ShellState {
    #[must_use]
    pub fn effective_bar_metrics(&self) -> &[MetricWidgetId] {
        &self.cached_metrics.bar[..self.cached_metrics.bar_len]
    }

    #[must_use]
    pub fn effective_drawer_metrics(&self) -> &[MetricWidgetId] {
        &self.cached_metrics.drawer[..self.cached_metrics.drawer_len]
    }

    pub fn recompute_effective_metrics(&mut self) {
        let mut bar = [MetricWidgetId::Audio; 9];
        let mut bar_len = 0usize;
        let mut drawer = [MetricWidgetId::Audio; 9];
        let mut drawer_len = 0usize;
        let cap = self.viewport.layout.max_bar_metrics;

        for slot in self.config.right_metrics {
            if !is_metric_compiled(slot.id) {
                continue;
            }
            match slot.placement {
                MetricPlacement::Bar => {
                    if bar_len < cap && bar_len < 9 {
                        bar[bar_len] = slot.id;
                        bar_len += 1;
                    } else if drawer_len < 9 {
                        drawer[drawer_len] = slot.id;
                        drawer_len += 1;
                    }
                }
                MetricPlacement::Drawer => {
                    if drawer_len < 9 {
                        drawer[drawer_len] = slot.id;
                        drawer_len += 1;
                    }
                }
                MetricPlacement::Hidden => {}
            }
        }
        self.cached_metrics = CachedRightMetrics {
            bar,
            bar_len,
            drawer,
            drawer_len,
        };
    }

    #[must_use]
    pub fn is_drawer_target(&self, target: BarHoverTarget) -> bool {
        let drawer = self.effective_drawer_metrics();
        if drawer.is_empty() {
            return false;
        }
        target == BarHoverTarget::ExpandSign
            || target.metric_id().is_some_and(|id| drawer.contains(&id))
    }

    #[must_use]
    pub fn is_animating_ui(&self) -> bool {
        if self.widgets.any_opaque_fullscreen() {
            return self.widgets.any_animating();
        }
        self.drawer_anim.is_animating() || self.widgets.any_animating()
    }

    #[must_use]
    pub fn clock_24h(&self) -> bool {
        #[cfg(feature = "widget-clock")]
        {
            self.widgets.clock.clock_24h()
        }
        #[cfg(not(feature = "widget-clock"))]
        {
            true
        }
    }

    #[must_use]
    pub fn resolved_color_scheme(&self) -> ResolvedColorScheme {
        self.config
            .color_scheme
            .resolve(self.snapshots.portal_settings.color_scheme)
    }

    #[must_use]
    pub fn active_palette(&self) -> &'static ThemePalette {
        self.config
            .palette
            .palette_for(self.resolved_color_scheme())
    }

    #[must_use]
    pub fn build_host_env<'a>(
        &'a self,
        quick_tiles: &'a [QuickSettingTile],
        toolbox_entries: &'a [ToolboxEntry],
        settings_entries: &'a [SettingEntry],
    ) -> HostEnv<'a> {
        let bar_occluded = self.widgets.any_opaque_fullscreen();
        let has_open_bar_popup = bar_occluded || self.widgets.any_overlay_open();
        HostEnv {
            viewport: self.viewport,
            palette: self.active_palette(),
            fonts: &self.fonts,
            anim: self.config.anim,
            snapshots: &self.snapshots,
            pinned_assets: &self.pinned_assets,
            asset_cache: &self.asset_cache,
            startup_hydrated: self.startup_hydrated,
            bar_occluded,
            has_open_bar_popup,
            caffeine_active: self.caffeine_active,
            clock_24h: self.clock_24h(),
            clock_alt: self.clock_alt,
            clock_slide_pinned: self.clock_slide_pinned,
            tray_count: self.tray_count,
            hovered_bar: self.hovered_bar,
            hover_anchor_x: self.hover_anchor_x,
            last_picked_color: self.last_picked_color,
            active_tool_badge: self.active_tool_badge,
            share_picker_active: self.share_picker_active,
            share_picker_popup_open: self.share_picker_popup_open,
            show_mpris: self.config.show_mpris && cfg!(feature = "widget-mpris"),
            quick_tiles,
            toolbox_entries,
            settings_entries,
        }
    }

    #[must_use]
    pub fn snapshot_config_doc(&self) -> TomlDoc {
        let mut doc = TomlDoc::new();
        self.config.write_to_doc(&mut doc);
        self.widgets.write_all_configs(&mut doc);
        doc
    }

    pub fn save_config(&mut self) {
        let doc = self.snapshot_config_doc();
        self.last_config_doc = doc.clone();
        // Best-effort atomic config persistence; failure is non-fatal to the live UI session.
        let _ = doc.save_to_path(&self.config_path);
    }

    #[must_use]
    fn collect_shell_quick_tiles(&self) -> Vec<QuickSettingTile> {
        let sfx_on = self.config.sound.xdg_sounds_enabled;
        vec![
            QuickSettingTile {
                id: "awake",
                icon: "\u{f0f4}",
                title: "Awake",
                status: if self.caffeine_active {
                    String::from("Active")
                } else {
                    String::from("Off")
                },
                active: self.caffeine_active,
                accent: PaletteRole::Peach,
                has_secondary_action: false,
            },
            QuickSettingTile {
                id: "sound_fx",
                icon: if sfx_on { "\u{f028}" } else { "\u{f0581}" },
                title: "Sound FX",
                status: if sfx_on {
                    String::from("On")
                } else {
                    String::from("Muted")
                },
                active: sfx_on,
                accent: PaletteRole::Green,
                has_secondary_action: false,
            },
        ]
    }

    #[must_use]
    fn collect_hub_data(&self) -> (Vec<QuickSettingTile>, Vec<ToolboxEntry>, Vec<SettingEntry>) {
        let base_env = self.build_host_env(&[], &[], &[]);
        let mut quick_tiles = self.collect_shell_quick_tiles();
        self.widgets
            .collect_quick_tiles(&base_env, &mut quick_tiles);
        quick_tiles.sort_by_key(|t| quick_tile_sort_rank(t.id));

        let mut toolbox_entries = Vec::new();
        self.widgets.collect_toolbox_entries(&mut toolbox_entries);

        let mut settings_entries = self.collect_shell_settings();
        self.widgets
            .collect_settings(&base_env, &mut settings_entries);

        (quick_tiles, toolbox_entries, settings_entries)
    }

    #[must_use]
    fn is_quick_menu_open(&self) -> bool {
        #[cfg(feature = "widget-quick-menu")]
        {
            self.widgets.quick_menu.is_popup_open()
        }
        #[cfg(not(feature = "widget-quick-menu"))]
        {
            false
        }
    }

    #[must_use]
    fn collect_shell_settings(&self) -> Vec<SettingEntry> {
        let mut out = Vec::with_capacity(32);

        // Appearance
        out.push(SettingEntry::new(
            SettingsSection::Appearance,
            "Theme & Shape",
            "theme.color_scheme",
            "Color Scheme",
            SettingControl::Dropdown {
                selected: self.config.color_scheme.index(),
                options: ColorSchemePreference::ALL
                    .into_iter()
                    .map(|c| c.label().to_owned())
                    .collect(),
            },
        ));
        out.push(SettingEntry::new(
            SettingsSection::Appearance,
            "Theme & Shape",
            "theme.palette",
            "Color Palette",
            SettingControl::Dropdown {
                selected: self.config.palette.index(),
                options: ColorPaletteId::ALL
                    .into_iter()
                    .map(|p| p.label().to_owned())
                    .collect(),
            },
        ));
        out.push(SettingEntry::new(
            SettingsSection::Appearance,
            "Theme & Shape",
            "theme.edge_style",
            "Edge Style",
            SettingControl::Dropdown {
                selected: self.config.edge_style.index(),
                options: EdgeStyle::ALL
                    .into_iter()
                    .map(|e| e.label().to_owned())
                    .collect(),
            },
        ));
        let display_roundness = match self.config.edge_style {
            EdgeStyle::Sharp => 0,
            EdgeStyle::Rounded => i64::from(self.config.rounded_strength),
        };
        out.push(SettingEntry::new(
            SettingsSection::Appearance,
            "Theme & Shape",
            "theme.rounded_strength",
            "Rounded Power",
            SettingControl::Stepper {
                value: display_roundness,
                min: 0,
                max: 200,
                step: 25,
                suffix: "%",
            },
        ));
        out.push(SettingEntry::new(
            SettingsSection::Appearance,
            "Theme & Shape",
            "theme.shadow_strength",
            "Shadow Strength",
            SettingControl::Stepper {
                value: i64::from(self.config.shadow_strength),
                min: 0,
                max: 100,
                step: 10,
                suffix: "%",
            },
        ));
        out.push(SettingEntry::new(
            SettingsSection::Appearance,
            "Theme & Shape",
            "bar.font_ui",
            "UI Font",
            SettingControl::TextInput {
                value: self.config.font_ui.clone(),
                placeholder: DEFAULT_FONT_UI,
                error: None,
            },
        ));
        out.push(SettingEntry::new(
            SettingsSection::Appearance,
            "Theme & Shape",
            "bar.font_mono",
            "Mono Font",
            SettingControl::TextInput {
                value: self.config.font_mono.clone(),
                placeholder: DEFAULT_FONT_MONO,
                error: None,
            },
        ));
        out.push(SettingEntry::new(
            SettingsSection::Appearance,
            "Motion",
            "general.animations_enabled",
            "UI Animations",
            SettingControl::Toggle(self.config.anim.animations_enabled),
        ));
        out.push(SettingEntry::new(
            SettingsSection::Appearance,
            "Motion",
            "general.respect_reduced_motion",
            "Respect Reduced Motion",
            SettingControl::Toggle(self.config.anim.respect_reduced_motion),
        ));
        out.push(SettingEntry::new(
            SettingsSection::Appearance,
            "Motion",
            "general.popup_anim_ms",
            "Popup Animation",
            SettingControl::Stepper {
                value: i64::from(self.config.anim.popup_anim_ms),
                min: 80,
                max: 400,
                step: 20,
                suffix: "ms",
            },
        ));

        // System Performance, Startup Backend & Config
        out.push(SettingEntry::new(
            SettingsSection::System,
            "Performance",
            "general.idle_trim_secs",
            "Idle Memory Trim",
            SettingControl::Stepper {
                value: i64::from(self.config.idle_trim_secs),
                min: 0,
                max: 600,
                step: 30,
                suffix: "s",
            },
        ));
        out.push(SettingEntry::new(
            SettingsSection::System,
            "Startup Backend",
            "general.renderer",
            "Renderer",
            SettingControl::Dropdown {
                selected: self.config.renderer.index(),
                options: RendererMode::ALL
                    .into_iter()
                    .map(|m| m.label().to_owned())
                    .collect(),
            },
        ));
        out.push(SettingEntry::new(
            SettingsSection::System,
            "Startup Backend",
            "general.memory_profile",
            "Memory Profile",
            SettingControl::Dropdown {
                selected: self.config.memory_profile.index(),
                options: MemoryProfile::ALL
                    .into_iter()
                    .map(|p| p.label().to_owned())
                    .collect(),
            },
        ));
        out.push(SettingEntry::new(
            SettingsSection::System,
            "Config",
            "general.reset_defaults",
            "Reset All Settings",
            SettingControl::Action {
                button_label: "Reset",
            },
        ));

        let bar_toggles: [(&'static str, &'static str, bool, bool); 10] = [
            (
                "widgets.show_logo",
                "Launcher Logo",
                self.config.show_logo,
                cfg!(feature = "widget-workspaces"),
            ),
            (
                "widgets.show_sysinfo",
                "SysInfo Reel",
                self.config.show_sysinfo,
                cfg!(feature = "widget-sysinfo"),
            ),
            (
                "widgets.show_workspaces",
                "Workspaces",
                self.config.show_workspaces,
                cfg!(feature = "widget-workspaces"),
            ),
            (
                "widgets.show_window_info",
                "Window Info",
                self.config.show_window_info,
                cfg!(feature = "widget-window-info"),
            ),
            (
                "widgets.show_notifications",
                "Notifications",
                self.config.show_notifications,
                cfg!(feature = "widget-notifications"),
            ),
            (
                "widgets.show_privacy",
                "Privacy Pill",
                self.config.show_privacy,
                cfg!(feature = "widget-privacy"),
            ),
            (
                "widgets.show_mpris",
                "Media",
                self.config.show_mpris,
                cfg!(feature = "widget-mpris"),
            ),
            (
                "widgets.show_clipboard",
                "Clipboard",
                self.config.show_clipboard,
                cfg!(feature = "widget-clipboard"),
            ),
            (
                "widgets.show_tray",
                "System Tray",
                self.config.show_tray,
                cfg!(feature = "widget-tray"),
            ),
            (
                "widgets.show_visualizer",
                "Audio Visualizer",
                self.config.show_visualizer,
                cfg!(feature = "widget-visualizer"),
            ),
        ];
        for (key, label, val, compiled) in bar_toggles {
            if compiled {
                out.push(SettingEntry::new(
                    SettingsSection::Bar,
                    "Bar Modules",
                    key,
                    label,
                    SettingControl::Toggle(val),
                ));
            }
        }

        let metric_len = self.config.right_metrics.len();
        for (idx, slot) in self.config.right_metrics.iter().enumerate() {
            if !is_metric_compiled(slot.id) {
                continue;
            }
            out.push(SettingEntry::new(
                SettingsSection::Bar,
                "Right Metrics",
                metric_setting_key(slot.id),
                slot.id.label(),
                SettingControl::MetricSlot {
                    id: slot.id,
                    placement: slot.placement,
                    can_move_up: idx > 0,
                    can_move_down: idx + 1 < metric_len,
                },
            ));
        }

        // Audio Sounds
        out.push(SettingEntry::new(
            SettingsSection::Audio,
            "XDG Event Sounds",
            "audio.xdg_sounds_enabled",
            "Event Sounds",
            SettingControl::Toggle(self.config.sound.xdg_sounds_enabled),
        ));
        out.push(SettingEntry::new(
            SettingsSection::Audio,
            "XDG Event Sounds",
            "audio.ui_feedback_sounds",
            "UI Feedback Sounds",
            SettingControl::Toggle(self.config.sound.ui_feedback_sounds),
        ));
        out.push(SettingEntry::new(
            SettingsSection::Audio,
            "XDG Event Sounds",
            "audio.notification_sounds",
            "Notification Sounds",
            SettingControl::Toggle(self.config.sound.notification_sounds),
        ));
        out.push(SettingEntry::new(
            SettingsSection::Audio,
            "XDG Event Sounds",
            "audio.sound_volume_pct",
            "Sound Volume",
            SettingControl::Stepper {
                value: i64::from(self.config.sound.sound_volume_pct),
                min: 10,
                max: 150,
                step: 10,
                suffix: "%",
            },
        ));
        out.push(SettingEntry::new(
            SettingsSection::Audio,
            "XDG Event Sounds",
            "audio.preview_sound",
            "Test Sound Cue",
            SettingControl::Action {
                button_label: "Play",
            },
        ));

        // System Polling
        out.push(SettingEntry::new(
            SettingsSection::System,
            "Telemetry Polling",
            "telemetry.telemetry_interval_secs",
            "CPU / Mem Poll",
            SettingControl::Stepper {
                value: i64::from(self.config.telemetry_interval_secs),
                min: 1,
                max: 10,
                step: 1,
                suffix: "s",
            },
        ));
        out.push(SettingEntry::new(
            SettingsSection::System,
            "Telemetry Polling",
            "telemetry.disk_interval_secs",
            "Disk Poll",
            SettingControl::Stepper {
                value: i64::from(self.config.disk_interval_secs),
                min: 10,
                max: 120,
                step: 10,
                suffix: "s",
            },
        ));

        out
    }

    fn apply_anim_globals(&self) {
        set_edge_style(self.config.edge_style);
        set_rounded_strength(self.config.rounded_strength);
        set_shadow_strength(self.config.shadow_strength);
        set_theme_is_light(self.resolved_color_scheme().is_light());
        set_animations_enabled(self.config.anim.animations_enabled);
        set_popup_anim_ms(self.config.anim.popup_anim_ms);
        set_reduced_motion(
            self.config.anim.respect_reduced_motion
                && self.snapshots.portal_settings.reduced_motion == PortalReducedMotion::Reduced,
        );
    }

    fn update_hover(&mut self, target: BarHoverTarget, entered: bool) {
        let in_drawer = self.is_drawer_target(target);
        if entered {
            if self.hovered_bar != target {
                self.hover_anchor_x = None;
            }
            self.hovered_bar = target;
            if in_drawer {
                self.drawer_anim.set_open(true);
                self.drawer_leave_deadline = None;
            } else {
                self.drawer_anim.set_open(false);
                self.drawer_leave_deadline = None;
            }
        } else if self.hovered_bar == target {
            self.hovered_bar = BarHoverTarget::None;
            self.hover_anchor_x = None;
            if in_drawer {
                self.drawer_leave_deadline = Some(Instant::now() + Duration::from_millis(120));
            }
        }
    }

    fn expire_drawer_leave(&mut self) {
        self.drawer_leave_deadline = None;
        if !self.is_drawer_target(self.hovered_bar) {
            self.drawer_anim.set_open(false);
        }
    }

    fn play_sound(&mut self, cue: SoundCue, ctx: &mut EffectCtx<'_, ShellMsg>) {
        let bridge = ShellBridge(ctx);
        self.sounds.play(cue, self.sounds_muted, &bridge);
    }
}

/// Main MVU `Application` wiring [`ShellState`] and [`WidgetRegistry`] into `waywi`.
#[derive(Debug)]
pub struct SinaDesktopWidget;

impl Application for SinaDesktopWidget {
    type State = ShellState;
    type Message = ShellMsg;

    fn init(ctx: &mut EffectCtx<'_, Self::Message>) -> Result<Self::State> {
        let config_path = default_runtime_config_path();
        let doc = TomlDoc::load_from_path(&config_path);
        let config = ShellConfig::from_doc(&doc);

        let bar_width = ctx
            .outputs()
            .first()
            .map(|o| o.logical_size.width.get())
            .filter(|w| *w >= 320.0)
            .unwrap_or(1920.0);
        let screen_height = ctx
            .outputs()
            .first()
            .map(|o| o.logical_size.height.get())
            .filter(|h| *h >= 240.0)
            .unwrap_or(1080.0);
        let viewport = Viewport::new(bar_width, screen_height);
        let fonts = ThemeFonts::new(&config.font_ui, &config.font_mono);

        let initial_scheme = config.color_scheme.resolve(PortalColorScheme::NoPreference);
        let initial_palette = config.palette.palette_for(initial_scheme);
        set_edge_style(config.edge_style);
        set_rounded_strength(config.rounded_strength);
        set_shadow_strength(config.shadow_strength);
        set_theme_is_light(initial_palette.is_light);
        set_animations_enabled(config.anim.animations_enabled);
        set_popup_anim_ms(config.anim.popup_anim_ms);

        let mut snapshots = SharedSnapshots {
            wifi_backend_pref: config.wifi_backend,
            wifi_allow_iwd: cfg!(feature = "wifi-iwd"),
            wifi_allow_nm: cfg!(feature = "wifi-nm"),
            ..SharedSnapshots::default()
        };
        init_hyprland_snapshots(&mut snapshots, ctx);

        let mut sounds = SoundEngine::new(
            if config_path.exists() {
                config.sound.xdg_sounds_enabled
            } else {
                SoundEngine::default().event_sounds_enabled
            },
            cfg!(test),
        );
        sounds.apply_config(&config.sound);

        let mut icon_lookup = XdgIconLookup::new();
        let mut asset_cache = PathAssetCache::default();
        let pinned_assets = AssetPinSet::default();

        let (widgets, init_actions) = {
            let empty_asset_cache = PathAssetCache::with_cap(0);
            let env = HostEnv {
                viewport,
                palette: initial_palette,
                fonts: &fonts,
                anim: config.anim,
                snapshots: &snapshots,
                pinned_assets: &pinned_assets,
                asset_cache: &empty_asset_cache,
                startup_hydrated: false,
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
                show_mpris: config.show_mpris && cfg!(feature = "widget-mpris"),
                quick_tiles: &[],
                toolbox_entries: &[],
                settings_entries: &[],
            };
            let mut svc = DispatchServices {
                ctx,
                sounds: &mut sounds,
                sounds_muted: false,
                icon_lookup: &mut icon_lookup,
                asset_cache: &mut asset_cache,
            };
            WidgetRegistry::init_all(&doc, &env, &mut svc)
        };

        let mut state = ShellState {
            config,
            config_path,
            last_config_doc: doc,
            viewport,
            fonts,
            snapshots,
            sounds,
            sounds_muted: false,
            icon_lookup,
            asset_cache,
            pinned_assets,
            startup_hydrated: false,
            bar_view_epoch: 0,
            caffeine_active: false,
            clock_alt: false,
            clock_slide_pinned: false,
            tray_count: 0,
            hovered_bar: BarHoverTarget::None,
            hover_anchor_x: None,
            last_picked_color: None,
            active_tool_badge: None,
            share_picker_active: false,
            share_picker_popup_open: false,
            drawer_anim: RevealAnim::new(TransitionSpec::tween(
                DRAWER_ANIM_DURATION,
                Easing::QuartOut,
            )),
            drawer_leave_deadline: None,
            desktop_entry_dirs: XdgBaseDirs::from_env().application_dirs(),
            desktop_scan_in_flight: false,
            desktop_rescan_pending: false,
            desktop_rescan_queued: false,
            desktop_last_scan_at: None,
            disk_mounts_refresh_in_flight: false,
            cached_metrics: CachedRightMetrics::default(),
            widgets,
        };
        state.recompute_effective_metrics();
        process_host_actions(&mut state, init_actions, ctx);
        Ok(state)
    }

    fn update(
        state: &mut Self::State,
        msg: Self::Message,
        ctx: &mut EffectCtx<'_, Self::Message>,
    ) -> Result<()> {
        if let Some(primary) = ctx.outputs().first()
            && state.viewport.sync(
                primary.logical_size.width.get(),
                primary.logical_size.height.get(),
            )
        {
            state.recompute_effective_metrics();
            state.bar_view_epoch = state.bar_view_epoch.wrapping_add(1);
        }

        let mut bump_bar = true;

        match msg {
            ShellMsg::Noop => {
                bump_bar = false;
            }
            ShellMsg::StartupHydrate => {
                if !state.startup_hydrated {
                    state.startup_hydrated = true;
                    let actions = run_with_env(state, ctx, |widgets, env, svc| {
                        widgets.hydrate_all(env, svc)
                    });
                    process_host_actions(state, actions, ctx);
                    state.sounds.preload_and_play_ready(
                        state.sounds_muted,
                        ctx,
                        ShellMsg::SoundAssetsPreloaded,
                    );
                }
            }
            ShellMsg::AnimationFrame(now) => {
                if state.drawer_anim.is_animating() {
                    state.drawer_anim.advance(now);
                }
                let actions = run_with_env(state, ctx, |widgets, env, svc| {
                    widgets.advance_animations(now, env, svc)
                });
                process_host_actions(state, actions, ctx);
            }
            ShellMsg::Widget(wmsg) => {
                bump_bar = state.widgets.affects_bar(&wmsg);
                let actions = run_with_env(state, ctx, |widgets, env, svc| {
                    widgets.dispatch_msg(wmsg, env, svc)
                });
                process_host_actions(state, actions, ctx);
            }
            ShellMsg::BarHover(target) => {
                state.update_hover(target, true);
            }
            ShellMsg::BarLeave(target) => {
                state.update_hover(target, false);
            }
            ShellMsg::BarHoverAnchorX(x) => {
                bump_bar = false;
                if state
                    .hover_anchor_x
                    .is_none_or(|prev| (prev - x).abs() > 0.5)
                {
                    state.hover_anchor_x = Some(x);
                }
            }
            ShellMsg::DrawerTimeoutCheck => {
                state.expire_drawer_leave();
            }
            ShellMsg::IpcControl {
                target,
                action,
                args,
            } => {
                handle_ipc_control(state, &target, action, &args, ctx);
            }
            ShellMsg::SharePickerRequestFile(path) => {
                let ev = AppEvent::SharePickerRequestFile(path);
                broadcast_app_event(state, &ev, ctx);
            }
            ShellMsg::ConfigFileChanged(ev) => {
                handle_config_hot_reload(state, ev, ctx);
            }
            ShellMsg::HyprEvent(ev) => {
                handle_hypr_event(state, &ev, ctx);
            }
            ShellMsg::DbusActionOutcome(res) => {
                handle_dbus_action_result(state, &res, ctx);
            }
            ShellMsg::AudioUpdated(snap) => {
                state.snapshots.audio = Some(Arc::clone(&snap));
                broadcast_system_event(state, &SystemEvent::AudioUpdated(&snap), ctx);
            }
            ShellMsg::CpuSampled(snap) => {
                broadcast_system_event(state, &SystemEvent::CpuSampled(&snap), ctx);
                state.snapshots.cpu = Some(snap);
            }
            ShellMsg::GpuSampled(snap) => {
                broadcast_system_event(state, &SystemEvent::GpuSampled(&snap), ctx);
                state.snapshots.gpu = Some(snap);
            }
            ShellMsg::SensorsSampled(sensors) => {
                #[cfg(feature = "widget-telemetry")]
                {
                    state.snapshots.cpu_temp_celsius =
                        widget_telemetry::pick_cpu_temperature(&sensors);
                }
                #[cfg(not(feature = "widget-telemetry"))]
                let _ = sensors;
            }
            ShellMsg::UptimeSampled(snap) => {
                state.snapshots.uptime = Some(snap);
                broadcast_system_event(state, &SystemEvent::UptimeSampled(&snap), ctx);
            }
            ShellMsg::MemorySampled(snap) => {
                broadcast_system_event(state, &SystemEvent::MemorySampled(&snap), ctx);
                state.snapshots.memory = Some(snap);
            }
            ShellMsg::DiskSampled(snap) => {
                state.snapshots.disk_mounts = snap.mounts;
                let mounts = state.snapshots.disk_mounts.clone();
                broadcast_system_event(state, &SystemEvent::DiskMountsUpdated(&mounts), ctx);
            }
            ShellMsg::DiskMountsLoaded(mounts) => {
                state.disk_mounts_refresh_in_flight = false;
                state.snapshots.disk_mounts = mounts;
                let snap_mounts = state.snapshots.disk_mounts.clone();
                broadcast_system_event(state, &SystemEvent::DiskMountsUpdated(&snap_mounts), ctx);
            }
            ShellMsg::NetworkSampled(snap) => {
                broadcast_system_event(state, &SystemEvent::NetworkSampled(&snap), ctx);
                state.snapshots.network = Some(snap);
            }
            ShellMsg::BatterySampled(snap) => {
                broadcast_system_event(state, &SystemEvent::BatterySampled(&snap), ctx);
                state.snapshots.batteries = snap;
            }
            ShellMsg::NetworkStackNameOwner(ev) => {
                handle_network_stack_owner(state, ev);
            }
            ShellMsg::NetworkManagerUpdated(snap) => {
                {
                    let bridge = ShellBridge(ctx);
                    state
                        .sounds
                        .observe_network(&snap, state.sounds_muted, &bridge);
                }
                broadcast_system_event(state, &SystemEvent::NetworkManagerUpdated(&snap), ctx);
                state.snapshots.nm = Some(*snap);
            }
            ShellMsg::IwdUpdated(snap) => {
                if state.snapshots.nm.is_none() {
                    let bridge = ShellBridge(ctx);
                    state.sounds.observe_iwd(&snap, state.sounds_muted, &bridge);
                }
                broadcast_system_event(state, &SystemEvent::IwdUpdated(&snap), ctx);
                state.snapshots.iwd = *snap;
            }
            ShellMsg::NetworkdUpdated(snap) => {
                broadcast_system_event(state, &SystemEvent::NetworkdUpdated(&snap), ctx);
                state.snapshots.networkd = Some(*snap);
            }
            ShellMsg::BluetoothUpdated(snap) => {
                {
                    let bridge = ShellBridge(ctx);
                    state
                        .sounds
                        .observe_bluetooth(&snap, state.sounds_muted, &bridge);
                }
                broadcast_system_event(state, &SystemEvent::BluetoothUpdated(&snap), ctx);
                state.snapshots.bluetooth = *snap;
            }
            ShellMsg::UDisksUpdated(snap) => {
                {
                    let bridge = ShellBridge(ctx);
                    state
                        .sounds
                        .observe_udisks(&snap, state.sounds_muted, &bridge);
                }
                broadcast_system_event(state, &SystemEvent::UDisksUpdated(&snap), ctx);
                state.snapshots.udisks = *snap;
            }
            ShellMsg::PowerProfilesUpdated(snap) => {
                broadcast_system_event(state, &SystemEvent::PowerProfilesUpdated(&snap), ctx);
                state.snapshots.power_profiles = Some(*snap);
            }
            ShellMsg::TimeTick(snap) => {
                state.snapshots.now = LocalDateTime::from_system_time(snap.wall_clock);
                broadcast_system_event(state, &SystemEvent::TimeTick(snap.wall_clock), ctx);
            }
            ShellMsg::PortalSettingsUpdated(snap) => {
                let prev_scheme = state.resolved_color_scheme();
                state.snapshots.portal_settings = snap;
                state.apply_anim_globals();
                let next_scheme = state.resolved_color_scheme();
                if next_scheme != prev_scheme {
                    broadcast_app_event(
                        state,
                        &AppEvent::PaletteChanged(state.config.palette),
                        ctx,
                    );
                } else {
                    bump_bar = false;
                }
            }
            ShellMsg::LowMemoryWarning(ev) => {
                bump_bar = false;
                broadcast_system_event(state, &SystemEvent::LowMemory(&ev), ctx);
                if ev.severity() >= LowMemorySeverity::Medium {
                    ctx.trim_memory();
                }
            }
            ShellMsg::UserIdle(ev) => {
                bump_bar = false;
                broadcast_system_event(state, &SystemEvent::UserIdle(&ev), ctx);
                if matches!(ev, IdleEvent::Idled(_)) {
                    ctx.trim_memory();
                }
            }
            ShellMsg::SoundAssetsPreloaded(resolved) => {
                bump_bar = false;
                state.sounds.merge_preloaded(resolved);
            }
            ShellMsg::DesktopEntriesChanged(_) => {
                bump_bar = false;
                if state.desktop_scan_in_flight {
                    state.desktop_rescan_queued = true;
                } else {
                    state.desktop_rescan_pending = true;
                }
            }
            ShellMsg::RescanDesktopEntries => {
                bump_bar = false;
                state.desktop_rescan_pending = false;
                start_desktop_entries_scan(state, ctx);
            }
            ShellMsg::DesktopEntriesLoaded(entries) => {
                bump_bar = false;
                state.desktop_scan_in_flight = false;
                state.desktop_last_scan_at = Some(Instant::now());
                if state.snapshots.desktop_entries_loaded {
                    state.icon_lookup.clear_results();
                }
                state.snapshots.desktop_entries = entries;
                state.snapshots.desktop_entries_loaded = true;
                broadcast_app_event(state, &AppEvent::DesktopEntriesLoaded, ctx);
                if state.desktop_rescan_queued {
                    state.desktop_rescan_queued = false;
                    state.desktop_rescan_pending = true;
                }
            }
        }

        if bump_bar && !state.widgets.any_opaque_fullscreen() {
            state.bar_view_epoch = state.bar_view_epoch.wrapping_add(1);
        }
        Ok(())
    }

    fn view(state: &Self::State) -> Surfaces<Self::Message> {
        let (quick_tiles, toolbox_entries, settings_entries) = if state.is_quick_menu_open() {
            state.collect_hub_data()
        } else {
            (Vec::new(), Vec::new(), Vec::new())
        };

        let env = state.build_host_env(&quick_tiles, &toolbox_entries, &settings_entries);

        let bar_memo_dep = (
            state.bar_view_epoch,
            state.viewport.bar_width.to_bits(),
            state.caffeine_active,
            env.palette.cache_key_u8(),
            state.config.edge_style.id_u8(),
            state.config.rounded_strength,
            state.fonts.epoch,
        );

        let mut surfaces = Surfaces::new();
        state.widgets.collect_surfaces(&env, &mut surfaces);
        surfaces
            .surface(Surface::memo("bar", &bar_memo_dep, |_| {
                build_main_panel(state, &env)
            }))
            .maybe_surface(build_bar_tooltip(state, &env))
    }

    fn subscriptions(state: &Self::State) -> Subscriptions<Self::Message> {
        let base = Subscriptions::new().with(Control::socket(CONTROL_SOCKET_NAME, |cmd| {
            parse_ipc_command(&cmd).unwrap_or(ShellMsg::Noop)
        }));

        let base = base.when(!state.startup_hydrated, |s| {
            s.with(Timer::once(
                "startup-hydrate",
                Duration::from_millis(50),
                ShellMsg::StartupHydrate,
            ))
        });

        #[cfg(not(test))]
        if !state.startup_hydrated {
            return base;
        }

        let telem_secs = u64::from(state.config.telemetry_interval_secs.clamp(1, 10));
        let disk_secs = u64::from(state.config.disk_interval_secs.clamp(10, 120));
        let battery_secs = u64::from(state.config.battery_poll_secs.clamp(1, 30));
        let idle_secs = u64::from(state.config.idle_trim_secs);

        let mut subs = base
            .with(Hyprland::subscribe(|ev| ShellMsg::HyprEvent(Box::new(ev))))
            .with(Dbus::action_results(|res| {
                ShellMsg::DbusActionOutcome(Box::new(res))
            }))
            .with(Audio::subscribe(ShellMsg::AudioUpdated))
            .with(System::cpu().every(Duration::from_secs(telem_secs), ShellMsg::CpuSampled))
            .with(System::gpu().every(
                Duration::from_secs(telem_secs.saturating_mul(2).max(2)),
                ShellMsg::GpuSampled,
            ))
            .with(System::sensors().every(
                Duration::from_secs(telem_secs.saturating_mul(2).max(2)),
                ShellMsg::SensorsSampled,
            ))
            .with(System::uptime().every(Duration::from_secs(5), ShellMsg::UptimeSampled))
            .with(System::memory().every(Duration::from_secs(telem_secs), ShellMsg::MemorySampled))
            .with(
                System::network().every(Duration::from_secs(telem_secs), ShellMsg::NetworkSampled),
            )
            .when(cfg!(feature = "widget-battery"), |s| {
                s.with(
                    System::battery()
                        .every(Duration::from_secs(battery_secs), ShellMsg::BatterySampled),
                )
            })
            .with(System::disk().every(Duration::from_secs(disk_secs), ShellMsg::DiskSampled))
            .with(System::time().every(Duration::from_secs(1), ShellMsg::TimeTick))
            .with(Dbus::watch_name(
                DbusBus::System,
                "org.freedesktop.NetworkManager",
                ShellMsg::NetworkStackNameOwner,
            ))
            .with(Dbus::watch_name(
                DbusBus::System,
                "net.connman.iwd",
                ShellMsg::NetworkStackNameOwner,
            ))
            .with(Dbus::watch_name(
                DbusBus::System,
                "org.freedesktop.network1",
                ShellMsg::NetworkStackNameOwner,
            ))
            .apply(|s| match state.snapshots.effective_wifi_backend() {
                waywi::dbus::PrimaryWifiBackend::NetworkManager => {
                    s.with(Dbus::network_manager(|snap| {
                        ShellMsg::NetworkManagerUpdated(Box::new(snap))
                    }))
                }
                waywi::dbus::PrimaryWifiBackend::Iwd => {
                    s.with(Dbus::iwd(|snap| ShellMsg::IwdUpdated(Box::new(snap))))
                }
                waywi::dbus::PrimaryWifiBackend::None => s,
            })
            .when(state.snapshots.net_stack.networkd_running, |s| {
                s.with(Dbus::networkd(|snap| {
                    ShellMsg::NetworkdUpdated(Box::new(snap))
                }))
            })
            .with(Dbus::bluetooth(|snap| {
                ShellMsg::BluetoothUpdated(Box::new(snap))
            }))
            .with(Dbus::udisks(|snap| ShellMsg::UDisksUpdated(Box::new(snap))))
            .with(Dbus::power_profiles(|snap| {
                ShellMsg::PowerProfilesUpdated(Box::new(snap))
            }))
            .with(Dbus::portal_settings(ShellMsg::PortalSettingsUpdated))
            .with(Dbus::memory_monitor(ShellMsg::LowMemoryWarning))
            .when(idle_secs > 0, |s| {
                s.with(Idle::notify(
                    Duration::from_secs(idle_secs),
                    ShellMsg::UserIdle,
                ))
            })
            .when(!cfg!(test), |s| {
                s.with(FileWatch::path(
                    "config-toml-watch",
                    state.config_path.clone(),
                    ShellMsg::ConfigFileChanged,
                ))
                .when(!state.desktop_entry_dirs.is_empty(), |s| {
                    s.with(FileWatch::paths(
                        "desktop-entries-watch",
                        state.desktop_entry_dirs.clone(),
                        ShellMsg::DesktopEntriesChanged,
                    ))
                })
            })
            .when(
                state.desktop_rescan_pending && !state.desktop_scan_in_flight,
                |s| {
                    s.with(Timer::once(
                        "desktop-entries-rescan",
                        DESKTOP_RESCAN_DEBOUNCE,
                        ShellMsg::RescanDesktopEntries,
                    ))
                },
            )
            .when(state.is_animating_ui(), |s| {
                s.with(Animation::frames("ui-anim", ShellMsg::AnimationFrame))
            })
            .when(state.drawer_leave_deadline.is_some(), |s| {
                s.with(Timer::once(
                    "drawer-leave-grace",
                    Duration::from_millis(125),
                    ShellMsg::DrawerTimeoutCheck,
                ))
            });

        let env = state.build_host_env(&[], &[], &[]);
        state.widgets.collect_subscriptions(&env, &mut subs);
        subs
    }
}

fn run_with_env<R>(
    state: &mut ShellState,
    ctx: &mut EffectCtx<'_, ShellMsg>,
    f: impl FnOnce(&mut WidgetRegistry, &HostEnv<'_>, &mut DispatchServices<'_, '_>) -> R,
) -> R {
    let (quick_tiles, toolbox_entries, settings_entries) = if state.is_quick_menu_open() {
        state.collect_hub_data()
    } else {
        (Vec::new(), Vec::new(), Vec::new())
    };
    let bar_occluded = state.widgets.any_opaque_fullscreen();
    let has_open_bar_popup = bar_occluded || state.widgets.any_overlay_open();
    let clock_24h = state.clock_24h();
    let empty_cache = PathAssetCache::default();
    let active_palette = state.active_palette();
    let env = HostEnv {
        viewport: state.viewport,
        palette: active_palette,
        fonts: &state.fonts,
        anim: state.config.anim,
        snapshots: &state.snapshots,
        pinned_assets: &state.pinned_assets,
        asset_cache: &empty_cache,
        startup_hydrated: state.startup_hydrated,
        bar_occluded,
        has_open_bar_popup,
        caffeine_active: state.caffeine_active,
        clock_24h,
        clock_alt: state.clock_alt,
        clock_slide_pinned: state.clock_slide_pinned,
        tray_count: state.tray_count,
        hovered_bar: state.hovered_bar,
        hover_anchor_x: state.hover_anchor_x,
        last_picked_color: state.last_picked_color,
        active_tool_badge: state.active_tool_badge,
        share_picker_active: state.share_picker_active,
        share_picker_popup_open: state.share_picker_popup_open,
        show_mpris: state.config.show_mpris && cfg!(feature = "widget-mpris"),
        quick_tiles: &quick_tiles,
        toolbox_entries: &toolbox_entries,
        settings_entries: &settings_entries,
    };
    let mut svc = DispatchServices {
        ctx,
        sounds: &mut state.sounds,
        sounds_muted: state.sounds_muted,
        icon_lookup: &mut state.icon_lookup,
        asset_cache: &mut state.asset_cache,
    };
    f(&mut state.widgets, &env, &mut svc)
}

fn broadcast_system_event(
    state: &mut ShellState,
    ev: &SystemEvent<'_>,
    ctx: &mut EffectCtx<'_, ShellMsg>,
) {
    let actions = run_with_env(state, ctx, |widgets, env, svc| {
        widgets.broadcast_system_event(ev, env, svc)
    });
    process_host_actions(state, actions, ctx);
}

fn broadcast_app_event(state: &mut ShellState, ev: &AppEvent, ctx: &mut EffectCtx<'_, ShellMsg>) {
    if let AppEvent::NotificationModeChanged { mutes_sounds } = ev {
        state.sounds_muted = *mutes_sounds;
    }
    if let AppEvent::ColorPicked { color, .. } = ev {
        state.last_picked_color = Some(*color);
    }
    let actions = run_with_env(state, ctx, |widgets, env, svc| {
        widgets.broadcast_app_event(ev, env, svc)
    });
    process_host_actions(state, actions, ctx);
}

fn process_host_actions(
    state: &mut ShellState,
    actions: Vec<HostAction>,
    ctx: &mut EffectCtx<'_, ShellMsg>,
) {
    let mut queue = std::collections::VecDeque::from(actions);
    let mut guard = 0usize;
    let mut bar_dirty = false;
    while let Some(action) = queue.pop_front() {
        guard += 1;
        if guard > 64 {
            break;
        }
        if matches!(
            action,
            HostAction::CloseOtherOverlays { .. }
                | HostAction::Emit(
                    AppEvent::PaletteChanged(_)
                        | AppEvent::ColorPicked { .. }
                        | AppEvent::NotificationModeChanged { .. }
                )
                | HostAction::SetCaffeine(_)
                | HostAction::ToggleCaffeine
                | HostAction::SetBarHover(_)
                | HostAction::ClearBarHover(_)
                | HostAction::ResetAllConfig
                | HostAction::ApplySetting { .. }
                | HostAction::TriggerQuickTile { .. }
                | HostAction::DispatchIpc { .. }
                | HostAction::UpdateClockAlt(_)
                | HostAction::UpdateTrayCount(_)
                | HostAction::UpdateSharePickerStatus { .. }
                | HostAction::UpdateActiveToolBadge(_)
                | HostAction::UpdateClockSlidePinned(_)
                | HostAction::UpdatePalette(_)
                | HostAction::UpdateFonts { .. }
        ) {
            bar_dirty = true;
        }
        match action {
            HostAction::CloseOtherOverlays { keep } => {
                let extra = run_with_env(state, ctx, |widgets, env, svc| {
                    widgets.close_other_overlays(Some(keep), env, svc)
                });
                queue.extend(extra);
            }
            HostAction::CloseOtherScreenTools { keep } => {
                let extra = run_with_env(state, ctx, |widgets, env, svc| {
                    widgets.close_other_screen_tools(Some(keep), env, svc)
                });
                queue.extend(extra);
            }
            HostAction::Emit(ev) => {
                if let AppEvent::NotificationModeChanged { mutes_sounds } = ev {
                    state.sounds_muted = mutes_sounds;
                }
                if let AppEvent::ColorPicked { color, .. } = ev {
                    state.last_picked_color = Some(color);
                }
                if let AppEvent::WidgetVisibilityChanged { key, visible } = ev {
                    match key {
                        "widgets.show_logo" => state.config.show_logo = visible,
                        "widgets.show_sysinfo" => state.config.show_sysinfo = visible,
                        "widgets.show_workspaces" => state.config.show_workspaces = visible,
                        "widgets.show_window_info" => state.config.show_window_info = visible,
                        "widgets.show_notifications" => state.config.show_notifications = visible,
                        "widgets.show_privacy" => state.config.show_privacy = visible,
                        "widgets.show_mpris" => state.config.show_mpris = visible,
                        "widgets.show_clipboard" => state.config.show_clipboard = visible,
                        "widgets.show_tray" => state.config.show_tray = visible,
                        "widgets.show_visualizer" => state.config.show_visualizer = visible,
                        _ => {}
                    }
                    bar_dirty = true;
                }
                let extra = run_with_env(state, ctx, |widgets, env, svc| {
                    widgets.broadcast_app_event(&ev, env, svc)
                });
                queue.extend(extra);
            }
            HostAction::SetCaffeine(active) => {
                if state.caffeine_active != active {
                    state.caffeine_active = active;
                    state.play_sound(
                        if active {
                            SoundCue::ToggleOn
                        } else {
                            SoundCue::ToggleOff
                        },
                        ctx,
                    );
                }
            }
            HostAction::ToggleCaffeine => {
                state.caffeine_active = !state.caffeine_active;
                state.play_sound(
                    if state.caffeine_active {
                        SoundCue::ToggleOn
                    } else {
                        SoundCue::ToggleOff
                    },
                    ctx,
                );
            }
            HostAction::SetBarHover(target) => state.update_hover(target, true),
            HostAction::ClearBarHover(target) => state.update_hover(target, false),
            HostAction::SetBarHoverAnchorX(x) => {
                if state
                    .hover_anchor_x
                    .is_none_or(|prev| (prev - x).abs() > 0.5)
                {
                    state.hover_anchor_x = Some(x);
                }
            }
            HostAction::PinAsset(id) => state.pinned_assets.pin(id),
            HostAction::UnpinAsset(id) => state.pinned_assets.unpin(id),
            HostAction::SaveConfig => state.save_config(),
            HostAction::ResetAllConfig => {
                state.config = ShellConfig::default();
                state
                    .fonts
                    .update(&state.config.font_ui, &state.config.font_mono);
                state.sounds.apply_config(&state.config.sound);
                state.apply_anim_globals();
                state.recompute_effective_metrics();
                let extra = run_with_env(state, ctx, |widgets, env, svc| {
                    widgets.reset_all_configs(env, svc)
                });
                queue.extend(extra);
                queue.push_back(HostAction::Emit(AppEvent::PaletteChanged(
                    state.config.palette,
                )));
                state.save_config();
                state.play_sound(SoundCue::ToggleOn, ctx);
            }
            HostAction::ApplySetting { key, value } => {
                let extra = handle_apply_setting(state, &key, &value, ctx);
                queue.extend(extra);
            }
            HostAction::TriggerQuickTile { tile_id, button } => {
                if tile_id == "awake" {
                    queue.push_back(HostAction::ToggleCaffeine);
                } else if tile_id == "sound_fx" {
                    queue.push_back(HostAction::ApplySetting {
                        key: String::from("audio.xdg_sounds_enabled"),
                        value: SettingValue::Toggle,
                    });
                } else {
                    let (_, extra) = run_with_env(state, ctx, |widgets, env, svc| {
                        widgets.dispatch_quick_tile(tile_id, button, env, svc)
                    });
                    queue.extend(extra);
                }
            }
            HostAction::DispatchIpc {
                target,
                action,
                args,
            } => {
                handle_ipc_control(state, &target, action, &args, ctx);
            }
            HostAction::RequestDesktopEntries => {
                let stale = state
                    .desktop_last_scan_at
                    .is_none_or(|t| t.elapsed() >= DESKTOP_RESCAN_MIN_INTERVAL);
                if !state.snapshots.desktop_entries_loaded || state.desktop_rescan_pending || stale
                {
                    start_desktop_entries_scan(state, ctx);
                }
            }
            HostAction::RequestDiskMountsRefresh => {
                if !state.disk_mounts_refresh_in_flight {
                    state.disk_mounts_refresh_in_flight = true;
                    ctx.spawn_blocking(
                        || waywi::system::disk::read_disk_mounts().unwrap_or_default(),
                        ShellMsg::DiskMountsLoaded,
                    );
                }
            }
            HostAction::UpdateMprisPlaying(playing) => {
                state.snapshots.has_active_mpris_playing = playing;
            }
            HostAction::UpdateClockAlt(alt) => {
                state.clock_alt = alt;
            }
            HostAction::UpdateTrayCount(count) => {
                state.tray_count = count;
            }
            HostAction::UpdateSharePickerStatus { active, popup_open } => {
                state.share_picker_active = active;
                state.share_picker_popup_open = popup_open;
            }
            HostAction::UpdateActiveToolBadge(badge) => {
                state.active_tool_badge = badge;
            }
            HostAction::UpdateClockSlidePinned(pinned) => {
                state.clock_slide_pinned = pinned;
                #[cfg(feature = "widget-clock")]
                state
                    .widgets
                    .clock
                    .on_clock_slide_pin_changed(pinned, state.hovered_bar.is_clock_group());
            }
            HostAction::UpdatePalette(pal) => {
                if state.config.palette != pal {
                    state.config.palette = pal;
                    state.save_config();
                    queue.push_back(HostAction::Emit(AppEvent::PaletteChanged(pal)));
                }
            }
            HostAction::UpdateFonts {
                ui_family,
                mono_family,
            } => {
                if state.fonts.update(ui_family, mono_family) {
                    state.config.font_ui.clone_from(&state.fonts.ui_family);
                    state.config.font_mono.clone_from(&state.fonts.mono_family);
                    state.save_config();
                }
            }
            HostAction::UpdateAnimConfig(anim) => {
                state.config.anim = anim;
                state.apply_anim_globals();
                state.save_config();
            }
            HostAction::RequestSharePickerToggle { anchor_x } => {
                #[cfg(feature = "widget-share-picker")]
                {
                    let extra = run_with_env(state, ctx, |widgets, env, svc| {
                        widgets.dispatch_msg(
                            WidgetMsg::SharePicker(Box::new(
                                widget_share_picker::SharePickerMsg::TogglePopup {
                                    anchor_x: Some(anchor_x),
                                },
                            )),
                            env,
                            svc,
                        )
                    });
                    queue.extend(extra);
                }
                #[cfg(not(feature = "widget-share-picker"))]
                let _ = anchor_x;
            }
            HostAction::RequestWifiPopupOpen => {
                #[cfg(feature = "widget-wifi")]
                {
                    let extra = run_with_env(state, ctx, |widgets, env, svc| {
                        widgets
                            .dispatch_ipc("wifi", IpcAction::Open, "", env, svc)
                            .1
                    });
                    queue.extend(extra);
                }
            }
            HostAction::RequestBluetoothPopupOpen => {
                #[cfg(feature = "widget-bluetooth")]
                {
                    let extra = run_with_env(state, ctx, |widgets, env, svc| {
                        widgets
                            .dispatch_ipc("bluetooth", IpcAction::Open, "", env, svc)
                            .1
                    });
                    queue.extend(extra);
                }
            }
            _ => {}
        }
    }
    if bar_dirty && !state.widgets.any_opaque_fullscreen() {
        state.bar_view_epoch = state.bar_view_epoch.wrapping_add(1);
    }
}

fn start_desktop_entries_scan(state: &mut ShellState, ctx: &mut EffectCtx<'_, ShellMsg>) {
    if state.desktop_scan_in_flight {
        state.desktop_rescan_queued = true;
        return;
    }
    state.desktop_scan_in_flight = true;
    state.desktop_rescan_pending = false;
    state.desktop_rescan_queued = false;
    ctx.spawn_blocking(
        || Arc::<[DesktopEntry]>::from(scan_desktop_entries()),
        ShellMsg::DesktopEntriesLoaded,
    );
}

fn handle_ipc_control(
    state: &mut ShellState,
    target: &str,
    action: IpcAction,
    args: &str,
    ctx: &mut EffectCtx<'_, ShellMsg>,
) {
    match target {
        "all" => {
            if action != IpcAction::Open {
                let actions = run_with_env(state, ctx, |widgets, env, svc| {
                    widgets.close_other_overlays(None, env, svc)
                });
                process_host_actions(state, actions, ctx);
            }
        }
        "caffeine" | "awake" | "inhibit" => {
            let want = resolve_next(state.caffeine_active, action);
            if want != state.caffeine_active {
                state.caffeine_active = want;
                state.play_sound(
                    if want {
                        SoundCue::ToggleOn
                    } else {
                        SoundCue::ToggleOff
                    },
                    ctx,
                );
            }
        }
        _ => {
            let (_, actions) = run_with_env(state, ctx, |widgets, env, svc| {
                widgets.dispatch_ipc(target, action, args, env, svc)
            });
            process_host_actions(state, actions, ctx);
        }
    }
}

fn handle_apply_setting(
    state: &mut ShellState,
    key: &str,
    value: &SettingValue,
    ctx: &mut EffectCtx<'_, ShellMsg>,
) -> Vec<HostAction> {
    let mut actions = Vec::new();
    match (key, value) {
        ("general.animations_enabled", SettingValue::Toggle) => {
            state.config.anim.animations_enabled = !state.config.anim.animations_enabled;
            state.apply_anim_globals();
            state.save_config();
            state.play_sound(toggle_cue(state.config.anim.animations_enabled), ctx);
            return actions;
        }
        ("general.respect_reduced_motion", SettingValue::Toggle) => {
            state.config.anim.respect_reduced_motion = !state.config.anim.respect_reduced_motion;
            state.apply_anim_globals();
            state.save_config();
            state.play_sound(toggle_cue(state.config.anim.respect_reduced_motion), ctx);
            return actions;
        }
        ("general.popup_anim_ms", SettingValue::Step(delta)) => {
            let cur = i32::from(state.config.anim.popup_anim_ms);
            let next = (cur + delta * 20).clamp(80, 400) as u16;
            if next != state.config.anim.popup_anim_ms {
                state.config.anim.popup_anim_ms = next;
                state.apply_anim_globals();
                state.save_config();
                state.play_sound(SoundCue::TabChanged, ctx);
            }
            return actions;
        }
        ("general.idle_trim_secs", SettingValue::Step(delta)) => {
            let cur = i32::from(state.config.idle_trim_secs);
            let next = if cur == 0 && *delta > 0 {
                30
            } else if cur <= 30 && *delta < 0 {
                0
            } else {
                (cur + delta * 30).clamp(0, 600) as u16
            };
            if next != state.config.idle_trim_secs {
                state.config.idle_trim_secs = next;
                state.save_config();
                state.play_sound(SoundCue::TabChanged, ctx);
            }
            return actions;
        }
        ("general.renderer", SettingValue::SelectIndex(idx)) => {
            state.config.renderer = RendererMode::from_index(*idx);
            state.save_config();
            state.play_sound(SoundCue::TabChanged, ctx);
            return actions;
        }
        ("general.memory_profile", SettingValue::SelectIndex(idx)) => {
            state.config.memory_profile = MemoryProfile::from_index(*idx);
            state.save_config();
            state.play_sound(SoundCue::TabChanged, ctx);
            return actions;
        }
        ("general.reset_defaults", SettingValue::TriggerAction) => {
            actions.push(HostAction::ResetAllConfig);
            return actions;
        }
        ("theme.color_scheme", SettingValue::SelectIndex(idx)) => {
            let next = ColorSchemePreference::from_index(*idx);
            if next != state.config.color_scheme {
                let prev_resolved = state.resolved_color_scheme();
                state.config.color_scheme = next;
                state.apply_anim_globals();
                state.save_config();
                if state.resolved_color_scheme() != prev_resolved {
                    actions.push(HostAction::Emit(AppEvent::PaletteChanged(
                        state.config.palette,
                    )));
                }
                state.play_sound(SoundCue::TabChanged, ctx);
            }
            return actions;
        }
        ("theme.palette", SettingValue::SelectIndex(idx)) => {
            let next = ColorPaletteId::from_index(*idx);
            if next != state.config.palette {
                state.config.palette = next;
                state.save_config();
                actions.push(HostAction::Emit(AppEvent::PaletteChanged(next)));
                state.play_sound(SoundCue::TabChanged, ctx);
            }
            return actions;
        }
        ("theme.edge_style", SettingValue::SelectIndex(idx)) => {
            let next = EdgeStyle::from_index(*idx);
            if next != state.config.edge_style {
                state.config.edge_style = next;
                set_edge_style(next);
                state.save_config();
                state.play_sound(SoundCue::TabChanged, ctx);
            }
            return actions;
        }
        ("theme.rounded_strength", SettingValue::Step(delta)) => {
            let current = match state.config.edge_style {
                EdgeStyle::Sharp => 0_i32,
                EdgeStyle::Rounded => i32::from(state.config.rounded_strength),
            };
            let next = (current + delta * 25).clamp(0, 200) as u8;
            if next == 0 {
                state.config.edge_style = EdgeStyle::Sharp;
                set_edge_style(EdgeStyle::Sharp);
            } else {
                state.config.edge_style = EdgeStyle::Rounded;
                state.config.rounded_strength = next;
                set_edge_style(EdgeStyle::Rounded);
                set_rounded_strength(next);
            }
            state.save_config();
            state.play_sound(SoundCue::TabChanged, ctx);
            return actions;
        }
        ("theme.shadow_strength", SettingValue::Step(delta)) => {
            let next = (i32::from(state.config.shadow_strength) + delta * 10).clamp(0, 100) as u8;
            if next != state.config.shadow_strength {
                state.config.shadow_strength = next;
                set_shadow_strength(next);
                state.save_config();
                state.play_sound(SoundCue::TabChanged, ctx);
            }
            return actions;
        }
        ("bar.font_ui", SettingValue::ApplyText(txt)) => {
            let next = if txt.trim().is_empty() {
                DEFAULT_FONT_UI.to_owned()
            } else {
                txt.trim().to_owned()
            };
            if state.fonts.update(next, state.config.font_mono.clone()) {
                state.config.font_ui.clone_from(&state.fonts.ui_family);
                state.save_config();
                state.play_sound(SoundCue::ToggleOn, ctx);
            }
            return actions;
        }
        ("bar.font_ui", SettingValue::ClearText) => {
            if state
                .fonts
                .update(DEFAULT_FONT_UI, state.config.font_mono.clone())
            {
                state.config.font_ui.clone_from(&state.fonts.ui_family);
                state.save_config();
            }
            state.play_sound(SoundCue::DialogCancel, ctx);
            return actions;
        }
        ("bar.font_mono", SettingValue::ApplyText(txt)) => {
            let next = if txt.trim().is_empty() {
                DEFAULT_FONT_MONO.to_owned()
            } else {
                txt.trim().to_owned()
            };
            if state.fonts.update(state.config.font_ui.clone(), next) {
                state.config.font_mono.clone_from(&state.fonts.mono_family);
                state.save_config();
                state.play_sound(SoundCue::ToggleOn, ctx);
            }
            return actions;
        }
        ("bar.font_mono", SettingValue::ClearText) => {
            if state
                .fonts
                .update(state.config.font_ui.clone(), DEFAULT_FONT_MONO)
            {
                state.config.font_mono.clone_from(&state.fonts.mono_family);
                state.save_config();
            }
            state.play_sound(SoundCue::DialogCancel, ctx);
            return actions;
        }
        ("audio.xdg_sounds_enabled", SettingValue::Toggle) => {
            state.config.sound.xdg_sounds_enabled = !state.config.sound.xdg_sounds_enabled;
            state.sounds.apply_config(&state.config.sound);
            state.save_config();
            state.play_sound(toggle_cue(state.config.sound.xdg_sounds_enabled), ctx);
            return actions;
        }
        ("audio.ui_feedback_sounds", SettingValue::Toggle) => {
            state.config.sound.ui_feedback_sounds = !state.config.sound.ui_feedback_sounds;
            state.sounds.apply_config(&state.config.sound);
            state.save_config();
            state.play_sound(toggle_cue(state.config.sound.ui_feedback_sounds), ctx);
            return actions;
        }
        ("audio.notification_sounds", SettingValue::Toggle) => {
            state.config.sound.notification_sounds = !state.config.sound.notification_sounds;
            state.sounds.apply_config(&state.config.sound);
            state.save_config();
            state.play_sound(toggle_cue(state.config.sound.notification_sounds), ctx);
            return actions;
        }
        ("audio.sound_volume_pct", SettingValue::Step(delta)) => {
            let cur = i32::from(state.config.sound.sound_volume_pct);
            let next = (cur + delta * 10).clamp(10, 150) as u16;
            if next != state.config.sound.sound_volume_pct {
                state.config.sound.sound_volume_pct = next;
                state.sounds.apply_config(&state.config.sound);
                state.save_config();
                state.play_sound(SoundCue::VolumeChange, ctx);
            }
            return actions;
        }
        ("audio.preview_sound", SettingValue::TriggerAction) => {
            state.play_sound(SoundCue::Bell, ctx);
            return actions;
        }
        ("telemetry.telemetry_interval_secs", SettingValue::Step(delta)) => {
            let cur = i32::from(state.config.telemetry_interval_secs);
            let next = (cur + delta).clamp(1, 10) as u8;
            if next != state.config.telemetry_interval_secs {
                state.config.telemetry_interval_secs = next;
                state.save_config();
                state.play_sound(SoundCue::TabChanged, ctx);
            }
            return actions;
        }
        ("telemetry.disk_interval_secs", SettingValue::Step(delta)) => {
            let cur = i32::from(state.config.disk_interval_secs);
            let next = (cur + delta * 10).clamp(10, 120) as u16;
            if next != state.config.disk_interval_secs {
                state.config.disk_interval_secs = next;
                state.save_config();
                state.play_sound(SoundCue::TabChanged, ctx);
            }
            return actions;
        }
        (_, SettingValue::CycleMetric(id)) => {
            let next = state.config.cycle_metric_placement(*id);
            state.recompute_effective_metrics();
            if state.effective_drawer_metrics().is_empty() {
                state.drawer_anim.snap_closed();
                state.drawer_leave_deadline = None;
            }
            state.save_config();
            state.play_sound(
                match next {
                    MetricPlacement::Bar | MetricPlacement::Drawer => SoundCue::ToggleOn,
                    MetricPlacement::Hidden => SoundCue::ToggleOff,
                },
                ctx,
            );
            return actions;
        }
        (_, SettingValue::MoveMetric { id, delta }) => {
            if state.config.move_metric(*id, *delta) {
                state.recompute_effective_metrics();
                state.save_config();
                state.play_sound(SoundCue::TabChanged, ctx);
            }
            return actions;
        }
        _ => {}
    }

    // Handle top-bar widget visibility toggles with a single source of truth.
    if let SettingValue::Toggle = value {
        let matched: Option<(&'static str, bool)> = match key {
            "widgets.show_logo" => {
                state.config.show_logo = !state.config.show_logo;
                Some(("widgets.show_logo", state.config.show_logo))
            }
            "widgets.show_sysinfo" => {
                state.config.show_sysinfo = !state.config.show_sysinfo;
                Some(("widgets.show_sysinfo", state.config.show_sysinfo))
            }
            "widgets.show_workspaces" => {
                state.config.show_workspaces = !state.config.show_workspaces;
                Some(("widgets.show_workspaces", state.config.show_workspaces))
            }
            "widgets.show_window_info" => {
                state.config.show_window_info = !state.config.show_window_info;
                Some(("widgets.show_window_info", state.config.show_window_info))
            }
            "widgets.show_notifications" => {
                state.config.show_notifications = !state.config.show_notifications;
                Some((
                    "widgets.show_notifications",
                    state.config.show_notifications,
                ))
            }
            "widgets.show_privacy" => {
                state.config.show_privacy = !state.config.show_privacy;
                Some(("widgets.show_privacy", state.config.show_privacy))
            }
            "widgets.show_mpris" => {
                state.config.show_mpris = !state.config.show_mpris;
                Some(("widgets.show_mpris", state.config.show_mpris))
            }
            "widgets.show_clipboard" => {
                state.config.show_clipboard = !state.config.show_clipboard;
                Some(("widgets.show_clipboard", state.config.show_clipboard))
            }
            "widgets.show_tray" => {
                state.config.show_tray = !state.config.show_tray;
                Some(("widgets.show_tray", state.config.show_tray))
            }
            "widgets.show_visualizer" => {
                state.config.show_visualizer = !state.config.show_visualizer;
                Some(("widgets.show_visualizer", state.config.show_visualizer))
            }
            _ => None,
        };
        if let Some((static_key, visible)) = matched {
            actions.push(HostAction::Emit(AppEvent::WidgetVisibilityChanged {
                key: static_key,
                visible,
            }));
            state.save_config();
            state.play_sound(toggle_cue(visible), ctx);
            return actions;
        }
    }

    // Mirror shell-side subscription tuning when widgets update shared polling/backend keys.
    if key == "wifi.backend"
        && let SettingValue::SelectIndex(idx) = value
    {
        let next = WifiBackendPref::from_index(*idx);
        state.config.wifi_backend = next;
        state.snapshots.wifi_backend_pref = next;
    } else if key == "battery.poll_interval_secs"
        && let SettingValue::Step(delta) = value
    {
        state.config.battery_poll_secs =
            (i32::from(state.config.battery_poll_secs) + delta).clamp(1, 30) as u16;
    }

    let (_, extra) = run_with_env(state, ctx, |widgets, env, svc| {
        widgets.apply_setting(key, value, env, svc)
    });
    actions.extend(extra);
    actions
}

fn handle_config_hot_reload(
    state: &mut ShellState,
    ev: FileWatchEvent,
    ctx: &mut EffectCtx<'_, ShellMsg>,
) {
    if !matches!(
        ev.kind,
        FileWatchKind::Modified
            | FileWatchKind::Created
            | FileWatchKind::Renamed
            | FileWatchKind::Overflow
    ) {
        return;
    }
    let Ok(contents) = std::fs::read_to_string(&state.config_path) else {
        return;
    };
    if contents.trim().is_empty() {
        return;
    }
    let doc = TomlDoc::parse(&contents);
    if doc == state.last_config_doc {
        return;
    }
    state.last_config_doc = doc.clone();

    let prev_palette = state.config.palette;
    let prev_scheme = state.resolved_color_scheme();
    state.config = ShellConfig::from_doc(&doc);
    state.snapshots.wifi_backend_pref = state.config.wifi_backend;
    state
        .fonts
        .update(&state.config.font_ui, &state.config.font_mono);
    state.sounds.apply_config(&state.config.sound);
    state.apply_anim_globals();
    state.recompute_effective_metrics();

    let actions = run_with_env(state, ctx, |widgets, env, svc| {
        widgets.load_all_configs(&doc, env, svc)
    });
    process_host_actions(state, actions, ctx);
    if state.config.palette != prev_palette || state.resolved_color_scheme() != prev_scheme {
        broadcast_app_event(state, &AppEvent::PaletteChanged(state.config.palette), ctx);
    }
}

fn handle_hypr_event(
    state: &mut ShellState,
    ev: &HyprlandEvent,
    ctx: &mut EffectCtx<'_, ShellMsg>,
) {
    let prev_ws_key = state.snapshots.active_workspace_key();
    let prev_ws_id = state.snapshots.active_ws_id;
    let mut client_changed = false;
    let mut ws_changed = false;

    match ev {
        HyprlandEvent::ActiveWindow { .. }
        | HyprlandEvent::ActiveWindowV2 { .. }
        | HyprlandEvent::WindowTitle { .. } => {
            refresh_active_client(state, ctx);
            client_changed = true;
        }
        HyprlandEvent::OpenWindow { .. }
        | HyprlandEvent::CloseWindow { .. }
        | HyprlandEvent::MoveWindowV2 { .. }
        | HyprlandEvent::Fullscreen(_) => {
            refresh_workspaces(state, ctx);
            refresh_active_client(state, ctx);
            client_changed = true;
        }
        HyprlandEvent::WorkspaceV2 { id, .. }
        | HyprlandEvent::FocusedMonitorV2 {
            workspace_id: id, ..
        } => {
            if id.get() > 0 {
                state.snapshots.active_ws_id = id.get();
            }
            if prev_ws_id != state.snapshots.active_ws_id {
                state.snapshots.prev_ws_id = prev_ws_id;
                ws_changed = true;
            }
            if ctx.hyprland().is_ok() {
                refresh_workspaces(state, ctx);
                refresh_active_client(state, ctx);
                client_changed = true;
            } else if id.get() > 0 {
                for w in &mut state.snapshots.workspaces {
                    w.focused = !w.is_special() && w.id == *id;
                }
            }
        }
        HyprlandEvent::ActiveSpecial { workspace_name, .. }
        | HyprlandEvent::ActiveSpecialV2 { workspace_name, .. } => {
            let trimmed = workspace_name.trim();
            state.snapshots.active_special = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            };
            ws_changed = true;
            refresh_workspaces(state, ctx);
        }
        HyprlandEvent::CreateWorkspaceV2 { .. }
        | HyprlandEvent::DestroyWorkspaceV2 { .. }
        | HyprlandEvent::MoveWorkspaceV2 { .. }
        | HyprlandEvent::RenameWorkspace { .. }
        | HyprlandEvent::ConfigReloaded
        | HyprlandEvent::Reconnected => {
            refresh_workspaces(state, ctx);
        }
        HyprlandEvent::Unknown { name, .. } if name.to_ascii_lowercase().contains("layout") => {
            refresh_workspaces(state, ctx);
        }
        _ => {}
    }

    broadcast_system_event(state, &SystemEvent::Hyprland(ev), ctx);

    if ws_changed {
        let current = state.snapshots.active_workspace_key();
        if prev_ws_key != current {
            broadcast_app_event(
                state,
                &AppEvent::WorkspaceChanged {
                    prev: prev_ws_key,
                    current,
                },
                ctx,
            );
        }
    }
    if client_changed {
        broadcast_app_event(state, &AppEvent::ActiveClientChanged, ctx);
    }
}

fn handle_network_stack_owner(state: &mut ShellState, ev: DbusNameOwnerEvent) {
    let present = ev.is_present();
    match ev.name.as_str() {
        "org.freedesktop.NetworkManager" => {
            state.snapshots.net_stack.nm_running = present;
            if !present {
                state.snapshots.nm = None;
            }
        }
        "net.connman.iwd" => {
            state.snapshots.net_stack.iwd_running = present;
            if !present {
                state.snapshots.iwd = IwdSnapshot::default();
            }
        }
        "org.freedesktop.network1" => {
            state.snapshots.net_stack.networkd_running = present;
            if !present {
                state.snapshots.networkd = None;
            }
        }
        _ => {}
    }
}

fn handle_dbus_action_result(
    state: &mut ShellState,
    res: &DbusActionResult,
    ctx: &mut EffectCtx<'_, ShellMsg>,
) {
    let (consumed, actions) = run_with_env(state, ctx, |widgets, env, svc| {
        widgets.dispatch_dbus_result(res, env, svc)
    });
    process_host_actions(state, actions, ctx);
    if consumed {
        return;
    }

    let had_error = res.error.is_some();
    if !had_error {
        return;
    }

    // Shell-level desktop / portal fallbacks for FileManager1 and OpenURI.
    if res.lane == DbusActionLane::Desktop && res.operation.starts_with("FileManager1.") {
        let path = waywi::desktop::file_uri_to_path(&res.target)
            .unwrap_or_else(|| PathBuf::from(&res.target));
        if let Ok(dbus) = ctx.dbus()
            && dbus
                .portal()
                .open_directory(&path, &PortalOpenUriOptions::default())
                .is_ok()
        {
            return;
        }
        let dir = path.parent().unwrap_or(path.as_path());
        // Best-effort fallback to xdg-open when FileManager1 and XDG Portal are unavailable.
        let _ = spawn_detached("xdg-open", [dir.as_os_str()]);
        return;
    }

    if res.lane == DbusActionLane::Portal && res.operation.starts_with("portal.OpenURI.") {
        let target = if res.operation == "portal.OpenURI.OpenDirectory" {
            std::path::Path::new(&res.target)
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| res.target.clone())
        } else {
            res.target.clone()
        };
        // Best-effort fallback to xdg-open when XDG Desktop Portal fails.
        let _ = spawn_detached("xdg-open", [target]);
        return;
    }

    state.play_sound(SoundCue::DialogError, ctx);
}

fn init_hyprland_snapshots(snaps: &mut SharedSnapshots, ctx: &EffectCtx<'_, ShellMsg>) {
    let Ok(hc) = ctx.hyprland() else {
        snaps.workspaces = vec![WorkspaceInfo {
            id: WorkspaceId::new(1),
            name: String::from("1"),
            focused: true,
            ..WorkspaceInfo::default()
        }];
        snaps.active_ws_id = 1;
        snaps.prev_ws_id = 1;
        return;
    };
    snaps.workspaces = hc.workspaces().unwrap_or_default();
    snaps.active_ws_id = snaps
        .workspaces
        .iter()
        .find(|w| w.focused)
        .map_or(1, |w| w.id.get());
    snaps.prev_ws_id = snaps.active_ws_id;
    snaps.hypr_version = hc.version().ok();
    snaps.active_client = hc.active_client().ok().flatten();
}

fn refresh_workspaces(state: &mut ShellState, ctx: &EffectCtx<'_, ShellMsg>) {
    if let Ok(hc) = ctx.hyprland()
        && let Ok(list) = hc.workspaces()
    {
        if let Some(focused) = list
            .iter()
            .find(|w| w.focused && !w.is_special() && w.id.get() > 0)
        {
            state.snapshots.active_ws_id = focused.id.get();
        }
        state.snapshots.workspaces = list;
    }
}

fn refresh_active_client(state: &mut ShellState, ctx: &EffectCtx<'_, ShellMsg>) {
    if let Ok(hc) = ctx.hyprland()
        && let Ok(client) = hc.active_client()
    {
        state.snapshots.active_client = client;
    }
}

static CONFIG_PATH_OVERRIDE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Overrides the configuration file path used by subsequent [`SinaDesktopWidget::init`] calls.
#[doc(hidden)]
pub fn set_config_path_override(path: Option<PathBuf>) {
    if let Ok(mut guard) = CONFIG_PATH_OVERRIDE.lock() {
        *guard = path;
    }
}

fn default_runtime_config_path() -> PathBuf {
    if let Ok(guard) = CONFIG_PATH_OVERRIDE.lock()
        && let Some(path) = guard.as_ref()
    {
        return path.clone();
    }
    if let Some(env_path) = std::env::var_os("SINA_DESKTOP_WIDGET_CONFIG")
        && !env_path.is_empty()
    {
        return PathBuf::from(env_path);
    }
    if cfg!(test) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static TEST_CFG_SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = TEST_CFG_SEQ.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!(
            "sina-desktop-widget-test-config-{}-{seq}.toml",
            std::process::id()
        ));
        // Best-effort cleanup of any previous temp config before test startup.
        let _ = std::fs::remove_file(&p);
        return p;
    }
    let p = TomlDoc::default_config_path();
    if let Some(parent) = p.parent() {
        // Best-effort directory creation; config save retries cleanly if needed.
        let _ = std::fs::create_dir_all(parent);
    }
    p
}

#[must_use]
const fn toggle_cue(on: bool) -> SoundCue {
    if on {
        SoundCue::ToggleOn
    } else {
        SoundCue::ToggleOff
    }
}

#[must_use]
const fn quick_tile_sort_rank(id: &str) -> u8 {
    match id.as_bytes() {
        b"awake" => 0,
        b"notify" => 1,
        b"wifi" => 2,
        b"bluetooth" => 3,
        b"power_profile" => 4,
        b"visualizer" => 5,
        b"sound_fx" => 6,
        _ => 99,
    }
}

#[must_use]
const fn is_metric_compiled(id: MetricWidgetId) -> bool {
    match id {
        MetricWidgetId::Audio => cfg!(feature = "widget-audio"),
        MetricWidgetId::Cpu
        | MetricWidgetId::Memory
        | MetricWidgetId::Network
        | MetricWidgetId::Gpu => cfg!(feature = "widget-telemetry"),
        MetricWidgetId::Battery => cfg!(feature = "widget-battery"),
        MetricWidgetId::Disk => cfg!(feature = "widget-disk"),
        MetricWidgetId::Wifi => cfg!(feature = "widget-wifi"),
        MetricWidgetId::Bluetooth => cfg!(feature = "widget-bluetooth"),
    }
}

#[must_use]
const fn metric_setting_key(id: MetricWidgetId) -> &'static str {
    match id {
        MetricWidgetId::Audio => "widgets.metric.audio",
        MetricWidgetId::Cpu => "widgets.metric.cpu",
        MetricWidgetId::Memory => "widgets.metric.memory",
        MetricWidgetId::Network => "widgets.metric.network",
        MetricWidgetId::Battery => "widgets.metric.battery",
        MetricWidgetId::Gpu => "widgets.metric.gpu",
        MetricWidgetId::Disk => "widgets.metric.disk",
        MetricWidgetId::Wifi => "widgets.metric.wifi",
        MetricWidgetId::Bluetooth => "widgets.metric.bluetooth",
    }
}
