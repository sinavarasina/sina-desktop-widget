//! Runtime IPC, system telemetry, VSync animation, and timer subscriptions.

use std::time::Duration;

use waywi::prelude::*;

use crate::app::ipc::{CONTROL_SOCKET_NAME, parse_ipc_command};
use crate::app::state::{Msg, State};

/// User inactivity delay before a `trim_memory()` sweep (pixel buffers, text/canvas/scale
/// caches, arena slabs, idle wl_shm slots) runs while nothing is drawing.
const IDLE_TRIM_TIMEOUT: Duration = Duration::from_secs(120);

pub fn build_subscriptions(state: &State) -> Subscriptions<Msg> {
    let mut subs = Subscriptions::new();
    subs.push(Control::socket(CONTROL_SOCKET_NAME, |cmd| {
        parse_ipc_command(&cmd).unwrap_or(Msg::Noop)
    }));

    // Stage 1 (pre-hydration): keep the first event-loop pass completely free of D-Bus worker
    // spawns and synchronous `System::*` probes so both `desktop-wallpaper` and `bar` receive
    // their Wayland `configure` and paint Frame 1 immediately.
    if !state.startup_hydrated {
        subs.push(Timer::once(
            "startup-hydrate",
            Duration::from_millis(50),
            Msg::StartupHydrate,
        ));
        #[cfg(not(test))]
        return subs;
    }

    subs.push(Hyprland::subscribe(Msg::HyprEvent));
    subs.push(Dbus::tray(|ev| Msg::TrayEvent(Box::new(ev))));
    subs.push(Dbus::notifications_with_capabilities(
        NotificationCapabilities::default()
            | NotificationCapabilities::PERSISTENCE
            | NotificationCapabilities::SOUND,
        |ev| Msg::NotificationEvent(Box::new(ev)),
    ));
    subs.push(Dbus::mpris(|ev| Msg::MprisEvent(Box::new(ev))));
    subs.push(Dbus::action_results(Msg::DbusActionOutcome));
    subs.push(Audio::subscribe(Msg::AudioUpdated));
    subs.push(System::cpu().every(Duration::from_secs(1), Msg::CpuSampled));
    subs.push(System::gpu().every(Duration::from_secs(2), Msg::GpuSampled));
    subs.push(System::sensors().every(Duration::from_secs(2), Msg::SensorsSampled));
    subs.push(System::uptime().every(Duration::from_secs(5), Msg::UptimeSampled));
    subs.push(System::memory().every(Duration::from_secs(1), Msg::MemorySampled));
    subs.push(System::network().every(Duration::from_secs(1), Msg::NetworkSampled));
    subs.push(System::disk().every(Duration::from_secs(30), Msg::DiskSampled));
    subs.push(System::time().every(Duration::from_secs(1), Msg::TimeTick));
    if state.config.widgets.show_privacy {
        subs.push(System::privacy().every(Duration::from_secs(2), Msg::PrivacySampled));
    }
    if state.config.widgets.show_clipboard {
        subs.push(Clipboard::subscribe_with(
            ClipboardWatchOptions::new()
                .selection(ClipboardSelection::Clipboard)
                .sensitive_policy(state.clipboard.sensitive_policy()),
            |ev| Msg::ClipboardEvent(Box::new(ev)),
        ));
    }
    subs.push(Dbus::watch_name(
        DbusBus::System,
        "org.freedesktop.NetworkManager",
        Msg::NetworkStackNameOwner,
    ));
    subs.push(Dbus::watch_name(
        DbusBus::System,
        "net.connman.iwd",
        Msg::NetworkStackNameOwner,
    ));
    subs.push(Dbus::watch_name(
        DbusBus::System,
        "org.freedesktop.network1",
        Msg::NetworkStackNameOwner,
    ));
    match state.net_stack.primary_wifi() {
        waywi::dbus::PrimaryWifiBackend::NetworkManager => {
            subs.push(Dbus::network_manager(Msg::NetworkManagerUpdated));
        }
        waywi::dbus::PrimaryWifiBackend::Iwd => {
            subs.push(Dbus::iwd(Msg::IwdUpdated));
            #[cfg(not(test))]
            subs.push(Dbus::iwd_agent(|ev| Msg::IwdAgentEvent(Box::new(ev))));
        }
        waywi::dbus::PrimaryWifiBackend::None => {}
    }
    if state.net_stack.networkd_running {
        subs.push(Dbus::networkd(Msg::NetworkdUpdated));
    }
    subs.push(Dbus::bluetooth(Msg::BluetoothUpdated));
    subs.push(Dbus::bluetooth_agent(|ev| {
        Msg::BluetoothAgentEvent(Box::new(ev))
    }));
    subs.push(Dbus::udisks(Msg::UDisksUpdated));
    subs.push(Dbus::logind(Msg::LogindEvent));
    subs.push(Dbus::power_profiles(Msg::PowerProfilesUpdated));
    subs.push(Dbus::portal_settings(Msg::PortalSettingsUpdated));
    subs.push(Dbus::memory_monitor(Msg::LowMemoryWarning));
    #[cfg(not(test))]
    subs.push(Dbus::polkit_agent(|ev| Msg::PolkitAgentEvent(Box::new(ev))));
    subs.push(Idle::notify(IDLE_TRIM_TIMEOUT, Msg::UserIdle));
    #[cfg(not(test))]
    subs.push(FileWatch::path(
        "config-toml-watch",
        state.config_path.clone(),
        Msg::ConfigFileChanged,
    ));

    let bar_occluded = state.has_opaque_fullscreen_overlay();

    // Single monitor-synchronized VSync subscription for all UI animations (0% idle CPU/GPU
    // once settled, automatic 60/120/144/240Hz adaptation, zero wakeups during DPMS off).
    if state.is_animating_ui() {
        subs.push(Animation::frames("ui-anim", Msg::AnimationFrame));
    }

    if !bar_occluded && state.scroller.needs_scroll() {
        subs.push(Timer::every(
            "window-scroll-tick",
            Duration::from_millis(180),
            Msg::ScrollTick,
        ));
    }
    if state.drawer_leave_deadline.is_some() {
        subs.push(Timer::once(
            "drawer-leave-grace",
            Duration::from_millis(125),
            Msg::DrawerTimeoutCheck,
        ));
    }
    if state.clock_menu_leave_deadline.is_some() {
        subs.push(Timer::once(
            "clock-menu-leave-grace",
            Duration::from_millis(145),
            Msg::ClockMenuTimeoutCheck,
        ));
    }
    // WayWi preserves the DDC/CI monitor topology cache across `stop()` and delivers push wakeups
    // via calloop ping, so subscribe only while Quick Settings is open (0% idle I2C polling,
    // instant cached display, and ~2s sync for manual monitor OSD adjustments).
    #[cfg(not(test))]
    if state.quick_menu.quick_settings_open {
        subs.push(System::brightness().every(Duration::from_secs(2), Msg::BrightnessSampled));
    }
    if state.quick_menu.power_menu_open && state.quick_menu.has_boot_loader_entries() {
        subs.push(Timer::every(
            "quick-menu-marquee",
            Duration::from_millis(200),
            Msg::QuickMenuMarqueeTick,
        ));
    }
    if state.quick_menu.pending_power.is_some() {
        subs.push(Timer::every(
            "power-countdown",
            Duration::from_secs(1),
            Msg::QuickMenuPowerTick,
        ));
    }
    if let Some(seq) = state.screenshot.active_preview_timeout_seq() {
        subs.push(Timer::once(
            ("screenshot-preview-timeout", seq),
            Duration::from_secs(5),
            Msg::ScreenshotPreviewTimeout(seq),
        ));
    }
    if !bar_occluded && !state.desktop_sprite.is_fading() && state.desktop_sprite.is_visible() {
        subs.push(Timer::once(
            ("desktop-sprite-blink", state.desktop_sprite.blink as u8),
            state.desktop_sprite.blink.duration(),
            Msg::DesktopSpriteBlinkTick,
        ));
        if let Some((nonce, step, dur)) = state.desktop_sprite.mouth_timer() {
            subs.push(Timer::once(
                ("desktop-sprite-mouth", nonce, step),
                dur,
                Msg::DesktopSpriteMouthTick,
            ));
        }
    }
    if !bar_occluded && state.has_attention_tray() {
        subs.push(Timer::every(
            "tray-blink",
            Duration::from_millis(500),
            Msg::TrayBlinkTick,
        ));
    }
    if !bar_occluded && state.notifications.active_ticker.is_some() {
        subs.push(Timer::every(
            "notif-ticker-tick",
            Duration::from_millis(28),
            Msg::NotifTickerTick,
        ));
    }
    if !bar_occluded && state.notifications.is_center_open() && !state.notifications.items.is_empty() {
        subs.push(Timer::every(
            "notif-center-marquee",
            Duration::from_millis(200),
            Msg::NotifCenterMarqueeTick,
        ));
    }
    if !bar_occluded && (state.mpris.has_active_session() || state.mpris.is_popup_open()) {
        subs.push(Timer::every(
            "mpris-tick",
            Duration::from_millis(200),
            Msg::MprisTick,
        ));
    }
    if state.bt_ui.has_pending_ops() {
        subs.push(Timer::every(
            "bt-pending-tick",
            Duration::from_millis(280),
            Msg::BtPendingTick,
        ));
    }
    if state.wifi_ui.has_pending_ops() || state.iwd.devices.iter().any(|d| d.scanning) {
        subs.push(Timer::every(
            "wifi-pending-tick",
            Duration::from_millis(280),
            Msg::WifiPendingTick,
        ));
    }
    if state.wifi_ui.is_popup_open() || (!bar_occluded && state.wifi_bar_needs_marquee()) {
        subs.push(Timer::every(
            "wifi-marquee",
            Duration::from_millis(240),
            Msg::WifiMarqueeTick,
        ));
    }
    if state.share_picker.is_active() && !state.share_picker.is_selecting_region() {
        subs.push(ForeignToplevel::subscribe(|snap| {
            Msg::SharePicker(crate::share_picker::state::PickerMsg::ToplevelsUpdated(snap))
        }));
    }
    if state.share_picker.is_popup_open() {
        subs.push(Timer::every(
            "share-picker-marquee",
            Duration::from_millis(220),
            Msg::SharePickerMarqueeTick,
        ));
    }
    if state.disk_ui.has_pending_ops() {
        subs.push(Timer::every(
            "disk-pending-tick",
            Duration::from_millis(280),
            Msg::DiskPendingTick,
        ));
    }
    if state.disk_ui.is_popup_open() {
        subs.push(Timer::every(
            "disk-marquee",
            Duration::from_millis(200),
            Msg::DiskMarqueeTick,
        ));
    }
    if state.audio_ui.is_popup_open() {
        subs.push(Timer::every(
            "mixer-marquee",
            Duration::from_millis(200),
            Msg::MixerMarqueeTick,
        ));
    }
    if state.should_capture_visualizer() {
        let needs_pcm = state.visualizer.mode.needs_pcm();
        let cfg = AudioCaptureConfig::new()
            .native_sample_rate()
            .channels(2)
            .frame_size(if needs_pcm {
                crate::app::visualizer::FFT_SIZE
            } else {
                crate::app::visualizer::VU_FRAME_SIZE
            })
            .update_interval(Duration::from_millis(33))
            .include_pcm(needs_pcm)
            .silence_threshold(2e-4);
        subs.push(Audio::capture(
            "bar-visualizer",
            AudioCaptureTarget::DefaultOutputMonitor,
            cfg,
            Msg::AudioCaptureFrame,
        ));
    }
    if state.drun.is_open() && !state.drun.match_indices.is_empty() {
        subs.push(Timer::every(
            "drun-marquee",
            Duration::from_millis(200),
            Msg::DrunMarqueeTick,
        ));
    }
    if state.polkit.is_open() {
        subs.push(Timer::every(
            "polkit-marquee",
            Duration::from_millis(200),
            Msg::PolkitMarqueeTick,
        ));
    }
    subs
}
