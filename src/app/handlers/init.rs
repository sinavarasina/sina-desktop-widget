//! Fast, non-blocking initial state construction; live D-Bus/PipeWire snapshots arrive
//! asynchronously from subscriptions while heavy scans defer to `Msg::StartupHydrate`.

use std::time::SystemTime;

use waywi::desktop::icons::XdgIconLookup;
use waywi::prelude::*;
use waywi::system::LocalDateTime;
use waywi::system::os::{read_hostname, read_os_info, read_uptime};

use crate::app::anim::RevealAnim;
use crate::app::asset_lru::PathAssetCache;
use crate::app::clipboard::probe_has_camera_hardware;
use crate::app::config::{DesktopPoseMode, SettingsUiState, WidgetConfig};
use crate::app::state::{
    AnnotateState, AudioControlTarget, AudioUiState, BluetoothUiState, ClipboardState,
    ColorPickerState, DRAWER_ANIM_DURATION, DesktopSpriteState, DiskUiState, DrunState,
    ForceKillState, ForegroundBooster, HoverTarget, MprisState, NotificationStore, PolkitUiState,
    QuickMenuState, ScreenshotState, SoundEngine, State, SysInfoState, WindowInfoState,
    WindowScroller, ZoomState,
};
use crate::theme::{GENTOO_MAUVE_SVG, WALLPAPER_PNG};

/// Decodes the embedded wallpaper PNG using `AssetSource::StaticBytes` (zero compressed heap copy)
/// and marks `AssetRetention::ReclaimAfterPresent` so decoded RGBA8 pixels reclaim to 0 B after present.
pub fn load_embedded_wallpaper(ctx: &mut EffectCtx<'_, crate::app::msg::Msg>) -> Option<ImageAsset> {
    let wp = ctx.load_image_static(WALLPAPER_PNG).ok()?;
    let _ = ctx.set_image_retention(wp, AssetRetention::ReclaimAfterPresent);
    Some(wp)
}

pub fn init_state(ctx: &mut EffectCtx<'_, crate::app::msg::Msg>) -> Result<State> {
    #[cfg(not(test))]
    let config_path = {
        let p = WidgetConfig::default_path();
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        p
    };
    #[cfg(test)]
    let config_path = {
        use std::sync::atomic::{AtomicU64, Ordering};
        static TEST_CFG_SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = TEST_CFG_SEQ.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!(
            "sina-desktop-widget-test-config-{}-{seq}.toml",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&p);
        p
    };
    let config = WidgetConfig::load_from_path(&config_path);
    let mut settings_ui = SettingsUiState::default();
    settings_ui.sync_from_config(&config);

    let logo_asset = ctx.load_image_static_sized(GENTOO_MAUVE_SVG, 64).ok();
    #[cfg(not(test))]
    let wallpaper_asset = match super::settings::load_configured_wallpaper(&config.wallpaper, ctx) {
        Ok(asset) => asset,
        Err(err) => {
            settings_ui.wallpaper_error = Some(err);
            load_embedded_wallpaper(ctx)
        }
    };
    #[cfg(test)]
    let wallpaper_asset = None;
    let icon_lookup = XdgIconLookup::new();
    let path_asset_cache = PathAssetCache::default();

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

    let (workspaces, active_ws_id, scroller, window_info, hypr_version) = init_hyprland(ctx);
    let sysinfo = SysInfoState::from_waywi(
        read_os_info().ok(),
        read_hostname().ok(),
        hypr_version,
        read_uptime().ok(),
    );
    #[cfg(not(test))]
    let notifications = NotificationStore::load_lazy(None);
    #[cfg(test)]
    let notifications = {
        use std::sync::atomic::{AtomicU64, Ordering};
        static TEST_SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!(
            "sina-desktop-widget-test-notif-{}-{seq}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&p);
        NotificationStore::load_lazy(Some(p))
    };
    #[cfg(not(test))]
    let mut sounds = SoundEngine::default();
    #[cfg(test)]
    let mut sounds = SoundEngine::new(true);
    // Honor GTK desktop preference if config hasn't explicitly disabled sounds, and always honor config.
    if config_path.exists() {
        sounds.apply_config(&config.audio);
    } else {
        sounds.ui_feedback_enabled = config.audio.ui_feedback_sounds;
        sounds.notification_sounds_enabled = config.audio.notification_sounds;
        sounds.volume_scale = (f32::from(config.audio.sound_volume_pct) / 100.0).clamp(0.1, 1.5);
    }

    let mut desktop_sprite = DesktopSpriteState::default();
    if let DesktopPoseMode::Pinned(idx) = config.sprite.desktop_pose {
        desktop_sprite.active_idx = idx;
    }

    let mut quick_menu = QuickMenuState::default();
    quick_menu.sprite_pose_idx = config.sprite.quick_menu_pose % 3;
    let mut clipboard = ClipboardState::default();
    clipboard.max_entries = usize::from(config.general.clipboard_max_items);
    clipboard.mask_secrets = config.general.clipboard_mask_secrets;
    clipboard.set_privacy_mode(config.general.clipboard_secret_mode.to_privacy_mode());
    let mut screenshot = ScreenshotState::default();
    screenshot.copy_to_clipboard = config.general.screenshot_copy_default;
    screenshot.save_to_file = config.general.screenshot_save_default;
    let mut visualizer = crate::app::visualizer::VisualizerState::default();
    visualizer.mode = config.widgets.visualizer_mode;
    visualizer.palette = config.audio.visualizer_palette;
    visualizer.gain_pct = config.audio.visualizer_gain_pct;
    let clock_alt = config.general.clock_alt_default;

    Ok(State {
        config,
        config_path,
        settings_ui,
        logo_asset,
        wallpaper_asset,
        desktop_sprite,
        sounds,
        icon_lookup,
        path_asset_cache,
        bar_width,
        screen_height,
        workspaces,
        active_ws_id,
        prev_ws_id: active_ws_id,
        active_special: None,
        sysinfo,
        scroller,
        window_info,
        booster: ForegroundBooster::default(),
        drun: DrunState::default(),
        annotate: AnnotateState::default(),
        zoom: ZoomState::default(),
        color_picker: ColorPickerState::default(),
        screenshot,
        clipboard,
        polkit: PolkitUiState::default(),
        force_kill: ForceKillState::default(),
        share_picker: crate::share_picker::host::SharePickerHost::default(),
        privacy: PrivacySnapshot::default(),
        has_camera_hw: probe_has_camera_hardware(),
        caffeine_active: false,
        notifications,
        mpris: MprisState::default(),
        tray_items: Vec::new(),
        tray_menu: None,
        pending_tray_menu: None,
        active_drag: None,
        brightness: None,
        power_profiles: None,
        portal_settings: PortalSettingsSnapshot::default(),
        blink_phase: false,
        audio: None,
        audio_target: AudioControlTarget::Sink,
        audio_ui: AudioUiState::default(),
        visualizer,
        cpu: None,
        cpu_temp_celsius: None,
        cpu_power_watts: None,
        cpu_power_tracker: super::super::state::CpuPowerTracker::default(),
        gpu: None,
        memory: None,
        network: None,
        net_stack: waywi::dbus::DetectedNetworkStack::default(),
        nm: None,
        iwd: waywi::dbus::IwdSnapshot::default(),
        networkd: None,
        wifi_ui: super::super::wifi::WifiUiState::default(),
        telemetry_graph: super::super::state::TelemetryGraphState::default(),
        disk_used_gb: 0.0,
        disk_free_gb: 0.0,
        disk_total_gb: 0.0,
        disk_pct_used: 0.0,
        disk_pct_free: 0.0,
        disk_mounts: Vec::new(),
        udisks: UDisksSnapshot::default(),
        disk_ui: DiskUiState::default(),
        bluetooth: BluetoothSnapshot::default(),
        bt_ui: BluetoothUiState::default(),
        now: LocalDateTime::from_system_time(SystemTime::now()),
        clock_alt,
        calendar_open: false,
        calendar_anim: RevealAnim::popup(),
        cal_year_mode: false,
        cal_month_offset: 0,
        clock_menu_anim: RevealAnim::popup(),
        clock_menu_leave_deadline: None,
        quick_menu,
        hovered: HoverTarget::None,
        hover_anchor_x: None,
        startup_hydrated: false,
        bar_view_epoch: 0,
        drawer_anim: RevealAnim::new(TransitionSpec::tween(
            DRAWER_ANIM_DURATION,
            Easing::CubicOut,
        )),
        drawer_leave_deadline: None,
    })
}

fn init_hyprland(
    ctx: &EffectCtx<'_, crate::app::msg::Msg>,
) -> (
    Vec<WorkspaceInfo>,
    i32,
    WindowScroller,
    WindowInfoState,
    Option<waywi::compositor::hyprland::HyprlandVersion>,
) {
    let mut scroller = WindowScroller::default();
    let mut window_info = WindowInfoState::default();
    let Ok(hc) = ctx.hyprland() else {
        return (
            vec![WorkspaceInfo {
                id: WorkspaceId::new(1),
                name: String::from("1"),
                focused: true,
                ..WorkspaceInfo::default()
            }],
            1,
            scroller,
            window_info,
            None,
        );
    };
    let workspaces = hc.workspaces().unwrap_or_default();
    let active_ws_id = workspaces
        .iter()
        .find(|w| w.focused)
        .map_or(1, |w| w.id.get());
    let hypr_version = hc.version().ok();
    if let Ok(Some(win)) = hc.active_client() {
        scroller.set_window(win.class.clone(), win.title.clone());
        // Defer `.desktop` directory scanning to `Msg::StartupHydrate` after frame 1 paints.
        window_info.set_client(Some(win), &[]);
    }
    (
        workspaces,
        active_ws_id,
        scroller,
        window_info,
        hypr_version,
    )
}
