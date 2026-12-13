//! Core application state, hover tracking, and drawer animation.

use std::sync::Arc;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use waywi::desktop::icons::XdgIconLookup;
use waywi::prelude::*;
use waywi::dbus::{PowerProfileSnapshot, TrayStatus};
use waywi::system::{
    BrightnessSnapshot, CpuSnapshot, DiskMount, DiskSnapshot, GpuSnapshot, LocalDateTime,
    MemorySnapshot, NetworkSnapshot, TimeFormat, shift_year_month,
};

use super::anim::RevealAnim;
pub use super::annotate::{AnnotateState, WorkspaceKey};
use super::asset_lru::PathAssetCache;
pub use super::audio::AudioUiState;
pub use super::bluetooth::BluetoothUiState;
pub use super::booster::ForegroundBooster;
pub use super::clipboard::ClipboardState;
pub use super::color_picker::ColorPickerState;
pub use super::config::{SettingsUiState, WidgetConfig};
pub use super::desktop_sprite::DesktopSpriteState;
pub use super::disk::DiskUiState;
pub use super::drun::DrunState;
pub use super::force_kill::ForceKillState;
pub use super::layout::ResponsiveLayout;
pub use super::mpris::MprisState;
pub use super::msg::Msg;
pub use super::notifications::NotificationStore;
pub use super::polkit::PolkitUiState;
pub use super::quick_menu::QuickMenuState;
pub use super::screenshot::ScreenshotState;
pub use super::scroller::WindowScroller;
pub use super::sounds::{SoundCue, SoundEngine};
pub use super::sysinfo::SysInfoState;
pub use super::telemetry::CpuPowerTracker;
pub use super::telemetry_graph::{TelemetryGraphKind, TelemetryGraphState};
pub use super::tray_cache::resolve_tray_icon;
use super::tray_cache::upsert_tray_entry_into;
pub use super::types::{
    ActiveSliderDrag, AudioControlTarget, HoverTarget, PendingTrayMenu, TrayEntry, TrayMenuPopup,
};
pub use super::visualizer::VisualizerState;
pub use super::window_info::WindowInfoState;
pub use super::zoom::ZoomState;

pub const DRAWER_ANIM_DURATION: Duration = Duration::from_millis(260);

pub struct State {
    pub config: WidgetConfig,
    pub config_path: PathBuf,
    pub settings_ui: SettingsUiState,
    pub logo_asset: Option<ImageAsset>,
    pub wallpaper_asset: Option<ImageAsset>,
    pub desktop_sprite: DesktopSpriteState,
    pub sounds: SoundEngine,
    pub icon_lookup: XdgIconLookup,
    pub path_asset_cache: PathAssetCache,
    pub bar_width: f32,
    pub screen_height: f32,

    pub workspaces: Vec<WorkspaceInfo>,
    pub active_ws_id: i32,
    pub prev_ws_id: i32,
    pub active_special: Option<String>,
    pub sysinfo: SysInfoState,
    pub scroller: WindowScroller,
    pub window_info: WindowInfoState,
    pub booster: ForegroundBooster,
    pub drun: DrunState,
    pub annotate: AnnotateState,
    pub zoom: ZoomState,
    pub color_picker: ColorPickerState,
    pub screenshot: ScreenshotState,
    pub clipboard: ClipboardState,
    pub polkit: PolkitUiState,
    pub force_kill: ForceKillState,
    pub privacy: PrivacySnapshot,
    pub has_camera_hw: bool,
    pub caffeine_active: bool,
    pub notifications: NotificationStore,
    pub mpris: MprisState,

    pub tray_items: Vec<TrayEntry>,
    pub tray_menu: Option<TrayMenuPopup>,
    pub pending_tray_menu: Option<PendingTrayMenu>,
    pub active_drag: Option<ActiveSliderDrag>,
    pub brightness: Option<BrightnessSnapshot>,
    pub power_profiles: Option<PowerProfileSnapshot>,
    pub blink_phase: bool,

    pub audio: Option<Arc<AudioSnapshot>>,
    pub audio_target: AudioControlTarget,
    pub audio_ui: AudioUiState,
    pub visualizer: VisualizerState,

    pub cpu: Option<CpuSnapshot>,
    pub cpu_temp_celsius: Option<f32>,
    pub cpu_power_watts: Option<f32>,
    pub cpu_power_tracker: CpuPowerTracker,
    pub gpu: Option<GpuSnapshot>,
    pub memory: Option<MemorySnapshot>,

    pub network: Option<NetworkSnapshot>,
    pub nm: Option<NetworkManagerSnapshot>,
    pub telemetry_graph: TelemetryGraphState,

    pub disk_used_gb: f64,
    pub disk_free_gb: f64,
    pub disk_total_gb: f64,
    pub disk_pct_used: f32,
    pub disk_pct_free: f32,
    pub disk_mounts: Vec<DiskMount>,
    pub udisks: UDisksSnapshot,
    pub disk_ui: DiskUiState,

    pub bluetooth: BluetoothSnapshot,
    pub bt_ui: BluetoothUiState,

    pub now: LocalDateTime,
    pub clock_alt: bool,
    pub calendar_open: bool,
    pub cal_year_mode: bool,
    pub cal_month_offset: i32,
    pub clock_menu_anim: RevealAnim,
    pub clock_menu_leave_deadline: Option<Instant>,
    pub quick_menu: QuickMenuState,

    pub hovered: HoverTarget,
    pub hover_anchor_x: Option<f32>,
    pub startup_hydrated: bool,
    /// Monotonic epoch keyed on `Surface::memo("bar", ...)`; frozen while an opaque fullscreen
    /// overlay covers the bar (or during pure overlay pointer motion) to prevent occluded `bar`
    /// GPU swapchain commits from stalling interactive fullscreen tools.
    pub bar_view_epoch: u64,
    pub drawer_anim: RevealAnim,
    pub drawer_leave_deadline: Option<Instant>,
}

impl State {
    /// Explicit logical viewport `(bar_width, screen_height)` for primary-output Wayland surfaces
    /// so live scale/resolution changes immediately send updated `layer_surface.set_size(...)`.
    #[must_use]
    pub fn viewport_size(&self) -> Size {
        Size::new(self.bar_width.logical_px(), self.screen_height.logical_px())
    }

    /// Computes responsive bar & popup layout sizing for the current logical output viewport.
    #[must_use]
    pub fn layout(&self) -> ResponsiveLayout {
        ResponsiveLayout::for_viewport(self.bar_width, self.screen_height)
    }

    /// Plays a standard XDG Sound Theme cue via the O(1)-cached [`SoundEngine`], honoring DND / No Sound.
    pub fn play_sound(&mut self, cue: SoundCue, ctx: &EffectCtx<'_, crate::app::msg::Msg>) {
        self.sounds
            .play(cue, self.notifications.mutes_sounds(), ctx);
    }

    #[must_use]
    pub fn has_attention_tray(&self) -> bool {
        self.tray_items
            .iter()
            .any(|e| e.snapshot.status == TrayStatus::NeedsAttention)
    }

    #[must_use]
    pub fn is_animating_drawer(&self) -> bool {
        self.drawer_anim.is_animating()
    }

    #[must_use]
    pub fn is_animating_clock_menu(&self) -> bool {
        self.clock_menu_anim.is_animating()
    }

    #[must_use]
    pub const fn is_animating_reels(&self) -> bool {
        self.sysinfo.is_animating() || self.window_info.is_animating()
    }

    /// True when any playback audio stream or playing MPRIS session is active, allowing the
    /// on-demand `Audio::capture` worker to run only while audio can actually be produced.
    #[must_use]
    pub fn has_active_audio_output(&self) -> bool {
        self.mpris.is_playing()
            || self.audio.as_ref().is_some_and(|a| {
                a.streams
                    .iter()
                    .any(|s| s.direction == AudioDirection::Output && !s.volume.muted)
            })
    }

    /// True when an opaque fullscreen tool (`screenshot`, `color_picker`, or Snapshot `zoom`)
    /// completely covers the bar and desktop wallpaper/sprite underneath.
    #[must_use]
    pub const fn has_opaque_fullscreen_overlay(&self) -> bool {
        self.screenshot.should_mount_surface()
            || self.color_picker.should_mount_surface()
            || (self.zoom.should_mount_surface() && !self.zoom.is_live())
    }

    /// True when `Audio::capture` should be subscribed for the right-bar visualizer.
    #[must_use]
    pub fn should_capture_visualizer(&self) -> bool {
        !self.has_opaque_fullscreen_overlay()
            && self.config.widgets.show_visualizer
            && self.layout().show_visualizer
            && self.has_active_audio_output()
    }

    /// True whenever any VSync UI animation is active and needs `Animation::frames`.
    #[must_use]
    pub fn is_animating_ui(&self) -> bool {
        if self.has_opaque_fullscreen_overlay() {
            return self.zoom.is_animating() || self.screenshot.is_animating_preview();
        }
        self.is_animating_drawer()
            || self.is_animating_clock_menu()
            || self.is_animating_reels()
            || self.quick_menu.is_animating_popup()
            || self.desktop_sprite.is_fading()
            || self.notifications.is_animating_center()
            || self.clipboard.is_animating_popup()
            || self.mpris.is_animating_popup()
            || self.mpris.is_animating_bar()
            || self.bt_ui.is_animating_popup()
            || self.disk_ui.is_animating_popup()
            || self.audio_ui.is_animating_popup()
            || self.telemetry_graph.is_animating_popup()
            || self.drun.is_animating()
            || self.annotate.is_animating()
            || self.zoom.is_animating()
            || self.screenshot.is_animating_preview()
            || self.polkit.is_animating()
            || self.force_kill.is_animating()
            || self.visualizer.is_decaying()
    }

    /// Advances all active VSync UI animations to `now`.
    pub fn advance_ui_animations(
        &mut self,
        now: Instant,
        ctx: &mut EffectCtx<'_, crate::app::msg::Msg>,
    ) {
        if self.drawer_anim.is_animating() {
            self.drawer_anim.advance(now);
        }
        if self.clock_menu_anim.is_animating() {
            self.clock_menu_anim.advance(now);
        }
        if self.sysinfo.is_animating() {
            self.sysinfo
                .advance_animation(now, self.cpu.as_ref(), self.memory.as_ref());
        }
        if self.window_info.is_animating() {
            self.window_info
                .advance_animation(now, self.booster.short_badge());
        }
        if self.quick_menu.is_animating_popup() {
            self.quick_menu.advance_popup_animation(now);
            if !self.quick_menu.is_popup_visible() {
                self.quick_menu.evict_sprite_pixels(ctx);
            }
        }
        if self.desktop_sprite.is_fading() {
            self.desktop_sprite.advance_fade(now, ctx);
        }
        if self.notifications.is_animating_center() {
            self.notifications.advance_center_animation(now);
        }
        if self.clipboard.is_animating_popup() {
            self.clipboard.advance_popup_animation(now);
            if !self.clipboard.is_popup_visible() {
                self.clipboard
                    .evict_thumbs(ctx, self.screenshot.preview_asset_id());
            }
        }
        if self.mpris.is_animating_popup() {
            self.mpris.advance_popup_animation(now);
        }
        if self.mpris.is_animating_bar() {
            let inner_w = self.layout().mpris_bar_text_inner_w();
            self.mpris.advance_bar_animation(now, inner_w);
        }
        if self.bt_ui.is_animating_popup() {
            self.bt_ui.advance_popup_animation(now);
        }
        if self.disk_ui.is_animating_popup() {
            self.disk_ui.advance_popup_animation(now);
        }
        if self.audio_ui.is_animating_popup() {
            self.audio_ui.advance_popup_animation(now);
        }
        if self.telemetry_graph.is_animating_popup() {
            self.telemetry_graph.advance_popup_animation(now);
        }
        if self.drun.is_animating() {
            self.drun.advance_animation(now);
        }
        if self.annotate.is_animating() {
            self.annotate.advance_animation(now);
        }
        if self.zoom.is_animating() {
            let res = self.zoom.advance(now);
            if let Some(old_snapshot) = res.unloaded_snapshot {
                ctx.unload_image(old_snapshot);
            }
            if let Some(live_z) = res.live_zoom_update
                && let Ok(hc) = ctx.hyprland()
            {
                let _ = hc.keyword("cursor:zoom_factor", &format!("{live_z:.3}"));
                if res.live_finished {
                    let _ = hc.keyword("cursor:zoom_disable_aa", "false");
                }
            }
        }
        if self.screenshot.is_animating_preview()
            && let Some(old_thumb) = self.screenshot.advance_preview_animation(now)
            && !self.clipboard.uses_asset(old_thumb.id)
        {
            ctx.unload_image(old_thumb);
        }
        if self.polkit.is_animating() {
            self.polkit.advance_animation(now);
        }
        if self.force_kill.is_animating() {
            self.force_kill.advance_animation(now);
        }
        if self.visualizer.is_decaying() {
            self.visualizer.advance_decay(now);
        }
    }

    /// True while Quick Menu keeps the Clock slide-out pinned open.
    #[must_use]
    pub const fn is_clock_slide_pinned(&self) -> bool {
        self.quick_menu.is_popup_open()
    }

    /// Resolves the canonical key for the currently focused Hyprland workspace (special, named, or numbered).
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

    /// Resolves effective `(bar_metrics, drawer_metrics)` after applying responsive overflow on
    /// narrow logical viewports so left and right bar clusters never collide.
    #[must_use]
    pub fn effective_right_metrics(
        &self,
    ) -> (
        Vec<super::config::RightMetricId>,
        Vec<super::config::RightMetricId>,
    ) {
        let mut bar_ids = self.config.widgets.bar_metrics();
        let mut drawer_ids = self.config.widgets.drawer_metrics();
        let cap = self.layout().max_bar_metrics;
        if bar_ids.len() > cap {
            let mut merged: Vec<_> = bar_ids.drain(cap..).collect();
            merged.append(&mut drawer_ids);
            drawer_ids = merged;
        }
        (bar_ids, drawer_ids)
    }

    #[must_use]
    pub fn is_drawer_target(&self, target: HoverTarget) -> bool {
        let (_, drawer_ids) = self.effective_right_metrics();
        if drawer_ids.is_empty() {
            return false;
        }
        target == HoverTarget::ExpandSign
            || target
                .right_metric_id()
                .is_some_and(|id| drawer_ids.contains(&id))
    }

    pub fn update_hover(&mut self, target: HoverTarget, entered: bool) {
        let target_in_drawer = self.is_drawer_target(target);
        if entered {
            if self.hovered != target {
                self.hover_anchor_x = None;
            }
            self.hovered = target;
            if target_in_drawer {
                self.drawer_anim.set_open(true);
                self.drawer_leave_deadline = None;
            } else {
                self.drawer_anim.set_open(false);
                self.drawer_leave_deadline = None;
            }
            if target.is_clock_group() {
                self.clock_menu_anim.set_open(true);
                self.clock_menu_leave_deadline = None;
            } else if !self.is_clock_slide_pinned() {
                self.clock_menu_anim.set_open(false);
                self.clock_menu_leave_deadline = None;
            }
        } else if self.hovered == target {
            self.hovered = HoverTarget::None;
            self.hover_anchor_x = None;
            if target_in_drawer {
                // Brief grace avoids flicker when sliding between `expand_sign` and drawer modules.
                self.drawer_leave_deadline = Some(Instant::now() + Duration::from_millis(120));
            }
            if target.is_clock_group() && !self.is_clock_slide_pinned() {
                // Brief grace avoids flicker when sliding across `Clock`, `ClockMenu`, and `ClockToolbox`.
                self.clock_menu_leave_deadline = Some(Instant::now() + Duration::from_millis(140));
            }
        }
    }

    pub fn expire_drawer_leave(&mut self) {
        self.drawer_leave_deadline = None;
        if !self.is_drawer_target(self.hovered) {
            self.drawer_anim.set_open(false);
        }
    }

    pub fn expire_clock_menu_leave(&mut self) {
        self.clock_menu_leave_deadline = None;
        if !self.hovered.is_clock_group() && !self.is_clock_slide_pinned() {
            self.clock_menu_anim.set_open(false);
        }
    }

    pub fn apply_disk_snapshot(&mut self, snap: &DiskSnapshot) {
        self.apply_disk_mounts(snap.mounts.clone());
    }

    pub fn apply_disk_mounts(&mut self, mounts: Vec<DiskMount>) {
        self.disk_mounts = mounts;
        if self.disk_mounts.is_empty() {
            self.disk_ui.selected_mount_idx = 0;
            return;
        }
        if self.disk_ui.selected_mount_idx >= self.disk_mounts.len() {
            self.disk_ui.selected_mount_idx = 0;
        }
        self.sync_selected_mount_metrics();
    }

    pub fn cycle_selected_mount(&mut self) {
        if self.disk_mounts.len() <= 1 {
            return;
        }
        self.disk_ui.selected_mount_idx =
            (self.disk_ui.selected_mount_idx + 1) % self.disk_mounts.len();
        self.sync_selected_mount_metrics();
    }

    pub fn sync_selected_mount_metrics(&mut self) {
        let selected = self
            .disk_mounts
            .get(self.disk_ui.selected_mount_idx)
            .or_else(|| {
                self.disk_mounts
                    .iter()
                    .find(|m| m.mount_point.as_os_str() == "/")
            })
            .or_else(|| self.disk_mounts.first());

        if let Some(m) = selected {
            const GB: f64 = 1_000_000_000.0;
            let total_b = m.total.as_bytes() as f64;
            let used_b = m.used.as_bytes() as f64;
            let free_b = m.free.as_bytes() as f64;
            self.disk_total_gb = total_b / GB;
            self.disk_used_gb = used_b / GB;
            self.disk_free_gb = free_b / GB;
            if total_b > 0.0 {
                self.disk_pct_used = ((used_b / total_b) * 100.0) as f32;
                self.disk_pct_free = ((free_b / total_b) * 100.0) as f32;
            }
        }
    }

    pub fn update_clock_from_system(&mut self, wall: SystemTime) {
        self.now = LocalDateTime::from_system_time(wall);
    }

    #[must_use]
    pub const fn time_format(&self) -> TimeFormat {
        if self.config.general.clock_24h {
            TimeFormat::H24
        } else {
            TimeFormat::H12
        }
    }

    #[must_use]
    pub fn clock_display(&self) -> String {
        if self.clock_alt {
            self.now.format_long_date()
        } else {
            self.now.format_hm(self.time_format())
        }
    }

    pub fn save_config(&self) {
        let _ = self.config.save_to_path(&self.config_path);
    }

    #[must_use]
    pub fn calendar_target_ym(&self) -> (i32, u8) {
        shift_year_month(self.now.year, self.now.month, self.cal_month_offset)
    }

    pub fn upsert_tray_entry(&mut self, new_entry: TrayEntry) {
        upsert_tray_entry_into(&mut self.tray_items, new_entry);
    }

    pub fn remove_tray_service(&mut self, service: &str) {
        self.tray_items.retain(|e| {
            e.snapshot.service != service
                && (e.snapshot.bus_name.is_empty() || e.snapshot.bus_name != service)
        });
        if self
            .tray_menu
            .as_ref()
            .is_some_and(|m| m.service == service || m.bus_name == service)
        {
            self.tray_menu = None;
        }
    }
}
