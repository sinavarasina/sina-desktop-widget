//! Runtime IPC, system telemetry, VSync animation, and timer subscriptions.

use std::time::Duration;

use waywi::prelude::*;

use crate::app::ipc::{CONTROL_SOCKET_NAME, parse_ipc_command};
use crate::app::state::{Msg, State};

/// User inactivity delay before a `trim_memory()` sweep (pixel buffers, text/canvas/scale
/// caches, arena slabs, idle wl_shm slots) runs while nothing is drawing.
const IDLE_TRIM_TIMEOUT: Duration = Duration::from_secs(120);

pub fn build_subscriptions(state: &State) -> Subscriptions<Msg> {
    let base = Subscriptions::new().with(Control::socket(CONTROL_SOCKET_NAME, |cmd| {
        parse_ipc_command(&cmd).unwrap_or(Msg::Noop)
    }));

    // Stage 1 (pre-hydration): keep the first event-loop pass completely free of D-Bus worker
    // spawns and synchronous `System::*` probes so both `desktop-wallpaper` and `bar` receive
    // their Wayland `configure` and paint Frame 1 immediately.
    let base = base.when(!state.startup_hydrated, |s| {
        s.with(Timer::once(
            "startup-hydrate",
            Duration::from_millis(50),
            Msg::StartupHydrate,
        ))
    });
    #[cfg(not(test))]
    if !state.startup_hydrated {
        return base;
    }

    let bar_occluded = state.has_opaque_fullscreen_overlay();

    base.with(Hyprland::subscribe(Msg::HyprEvent))
        .with(Dbus::tray(|ev| Msg::TrayEvent(Box::new(ev))))
        .with(Dbus::notifications_with_capabilities(
            NotificationCapabilities::default()
                | NotificationCapabilities::PERSISTENCE
                | NotificationCapabilities::SOUND,
            |ev| Msg::NotificationEvent(Box::new(ev)),
        ))
        .with(Dbus::mpris(|ev| Msg::MprisEvent(Box::new(ev))))
        .with(Dbus::action_results(Msg::DbusActionOutcome))
        .with(Audio::subscribe(Msg::AudioUpdated))
        .with(System::cpu().every(Duration::from_secs(1), Msg::CpuSampled))
        .with(System::gpu().every(Duration::from_secs(2), Msg::GpuSampled))
        .with(System::sensors().every(Duration::from_secs(2), Msg::SensorsSampled))
        .with(System::uptime().every(Duration::from_secs(5), Msg::UptimeSampled))
        .with(System::memory().every(Duration::from_secs(1), Msg::MemorySampled))
        .with(System::network().every(Duration::from_secs(1), Msg::NetworkSampled))
        .with(System::disk().every(Duration::from_secs(30), Msg::DiskSampled))
        .with(System::time().every(Duration::from_secs(1), Msg::TimeTick))
        .when(state.config.widgets.show_privacy, |s| {
            s.with(System::privacy().every(Duration::from_secs(2), Msg::PrivacySampled))
        })
        .when(state.config.widgets.show_clipboard, |s| {
            s.with(Clipboard::subscribe_with(
                ClipboardWatchOptions::new()
                    .selection(ClipboardSelection::Clipboard)
                    .sensitive_policy(state.clipboard.sensitive_policy()),
                |ev| Msg::ClipboardEvent(Box::new(ev)),
            ))
        })
        .with(Dbus::watch_name(
            DbusBus::System,
            "org.freedesktop.NetworkManager",
            Msg::NetworkStackNameOwner,
        ))
        .with(Dbus::watch_name(
            DbusBus::System,
            "net.connman.iwd",
            Msg::NetworkStackNameOwner,
        ))
        .with(Dbus::watch_name(
            DbusBus::System,
            "org.freedesktop.network1",
            Msg::NetworkStackNameOwner,
        ))
        .apply(|s| match state.net_stack.primary_wifi() {
            waywi::dbus::PrimaryWifiBackend::NetworkManager => {
                s.with(Dbus::network_manager(Msg::NetworkManagerUpdated))
            }
            waywi::dbus::PrimaryWifiBackend::Iwd => s
                .with(Dbus::iwd(Msg::IwdUpdated))
                .when(!cfg!(test), |s| {
                    s.with(Dbus::iwd_agent(|ev| Msg::IwdAgentEvent(Box::new(ev))))
                }),
            waywi::dbus::PrimaryWifiBackend::None => s,
        })
        .when(state.net_stack.networkd_running, |s| {
            s.with(Dbus::networkd(Msg::NetworkdUpdated))
        })
        .with(Dbus::bluetooth(Msg::BluetoothUpdated))
        .with(Dbus::bluetooth_agent(|ev| {
            Msg::BluetoothAgentEvent(Box::new(ev))
        }))
        .with(Dbus::udisks(Msg::UDisksUpdated))
        .with(Dbus::logind(Msg::LogindEvent))
        .with(Dbus::power_profiles(Msg::PowerProfilesUpdated))
        .with(Dbus::portal_settings(Msg::PortalSettingsUpdated))
        .with(Dbus::memory_monitor(Msg::LowMemoryWarning))
        .when(!cfg!(test), |s| {
            s.with(Dbus::polkit_agent(|ev| Msg::PolkitAgentEvent(Box::new(ev))))
        })
        .with(Idle::notify(IDLE_TRIM_TIMEOUT, Msg::UserIdle))
        .when(!cfg!(test), |s| {
            s.with(FileWatch::path(
                "config-toml-watch",
                state.config_path.clone(),
                Msg::ConfigFileChanged,
            ))
        })
        // Single monitor-synchronized VSync subscription for all UI animations (0% idle CPU/GPU
        // once settled, automatic 60/120/144/240Hz adaptation, zero wakeups during DPMS off).
        .when(state.is_animating_ui(), |s| {
            s.with(Animation::frames("ui-anim", Msg::AnimationFrame))
        })
        .when(!bar_occluded && state.scroller.needs_scroll(), |s| {
            s.with(Timer::every(
                "window-scroll-tick",
                Duration::from_millis(180),
                Msg::ScrollTick,
            ))
        })
        .when(state.drawer_leave_deadline.is_some(), |s| {
            s.with(Timer::once(
                "drawer-leave-grace",
                Duration::from_millis(125),
                Msg::DrawerTimeoutCheck,
            ))
        })
        .when(state.clock_menu_leave_deadline.is_some(), |s| {
            s.with(Timer::once(
                "clock-menu-leave-grace",
                Duration::from_millis(145),
                Msg::ClockMenuTimeoutCheck,
            ))
        })
        // WayWi preserves the DDC/CI monitor topology cache across `stop()` and delivers push
        // wakeups via calloop ping, so subscribe only while Quick Settings is open.
        .when(!cfg!(test) && state.quick_menu.quick_settings_open, |s| {
            s.with(System::brightness().every(Duration::from_secs(2), Msg::BrightnessSampled))
        })
        .when(
            state.quick_menu.power_menu_open && state.quick_menu.has_boot_loader_entries(),
            |s| {
                s.with(Timer::every(
                    "quick-menu-marquee",
                    Duration::from_millis(200),
                    Msg::QuickMenuMarqueeTick,
                ))
            },
        )
        .when(state.quick_menu.pending_power.is_some(), |s| {
            s.with(Timer::every(
                "power-countdown",
                Duration::from_secs(1),
                Msg::QuickMenuPowerTick,
            ))
        })
        .when_some(state.screenshot.active_preview_timeout_seq(), |s, seq| {
            s.with(Timer::once(
                ("screenshot-preview-timeout", seq),
                Duration::from_secs(5),
                Msg::ScreenshotPreviewTimeout(seq),
            ))
        })
        .when(
            !bar_occluded && !state.desktop_sprite.is_fading() && state.desktop_sprite.is_visible(),
            |s| {
                s.with(Timer::once(
                    ("desktop-sprite-blink", state.desktop_sprite.blink as u8),
                    state.desktop_sprite.blink.duration(),
                    Msg::DesktopSpriteBlinkTick,
                ))
                .when_some(state.desktop_sprite.mouth_timer(), |s, (nonce, step, dur)| {
                    s.with(Timer::once(
                        ("desktop-sprite-mouth", nonce, step),
                        dur,
                        Msg::DesktopSpriteMouthTick,
                    ))
                })
            },
        )
        .when(!bar_occluded && state.has_attention_tray(), |s| {
            s.with(Timer::every(
                "tray-blink",
                Duration::from_millis(500),
                Msg::TrayBlinkTick,
            ))
        })
        .when(!bar_occluded && state.notifications.active_ticker.is_some(), |s| {
            s.with(Timer::every(
                "notif-ticker-tick",
                Duration::from_millis(28),
                Msg::NotifTickerTick,
            ))
        })
        .when(
            !bar_occluded
                && state.notifications.is_center_open()
                && !state.notifications.items.is_empty(),
            |s| {
                s.with(Timer::every(
                    "notif-center-marquee",
                    Duration::from_millis(200),
                    Msg::NotifCenterMarqueeTick,
                ))
            },
        )
        .when(
            !bar_occluded && (state.mpris.has_active_session() || state.mpris.is_popup_open()),
            |s| {
                s.with(Timer::every(
                    "mpris-tick",
                    Duration::from_millis(200),
                    Msg::MprisTick,
                ))
            },
        )
        .when(state.bt_ui.has_pending_ops(), |s| {
            s.with(Timer::every(
                "bt-pending-tick",
                Duration::from_millis(280),
                Msg::BtPendingTick,
            ))
        })
        .when(
            state.wifi_ui.has_pending_ops() || state.iwd.devices.iter().any(|d| d.scanning),
            |s| {
                s.with(Timer::every(
                    "wifi-pending-tick",
                    Duration::from_millis(280),
                    Msg::WifiPendingTick,
                ))
            },
        )
        .when(
            state.wifi_ui.is_popup_open() || (!bar_occluded && state.wifi_bar_needs_marquee()),
            |s| {
                s.with(Timer::every(
                    "wifi-marquee",
                    Duration::from_millis(240),
                    Msg::WifiMarqueeTick,
                ))
            },
        )
        .when(
            state.share_picker.is_active() && !state.share_picker.is_selecting_region(),
            |s| {
                s.with(ForeignToplevel::subscribe(|snap| {
                    Msg::SharePicker(crate::share_picker::state::PickerMsg::ToplevelsUpdated(snap))
                }))
            },
        )
        .when(state.share_picker.is_popup_open(), |s| {
            s.with(Timer::every(
                "share-picker-marquee",
                Duration::from_millis(220),
                Msg::SharePickerMarqueeTick,
            ))
        })
        .when(state.disk_ui.has_pending_ops(), |s| {
            s.with(Timer::every(
                "disk-pending-tick",
                Duration::from_millis(280),
                Msg::DiskPendingTick,
            ))
        })
        .when(state.disk_ui.is_popup_open(), |s| {
            s.with(Timer::every(
                "disk-marquee",
                Duration::from_millis(200),
                Msg::DiskMarqueeTick,
            ))
        })
        .when(state.audio_ui.is_popup_open(), |s| {
            s.with(Timer::every(
                "mixer-marquee",
                Duration::from_millis(200),
                Msg::MixerMarqueeTick,
            ))
        })
        .when(state.should_capture_visualizer(), |s| {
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
            s.with(Audio::capture(
                "bar-visualizer",
                AudioCaptureTarget::DefaultOutputMonitor,
                cfg,
                Msg::AudioCaptureFrame,
            ))
        })
        .when(state.drun.is_open() && !state.drun.match_indices.is_empty(), |s| {
            s.with(Timer::every(
                "drun-marquee",
                Duration::from_millis(200),
                Msg::DrunMarqueeTick,
            ))
        })
        .when(state.polkit.is_open(), |s| {
            s.with(Timer::every(
                "polkit-marquee",
                Duration::from_millis(200),
                Msg::PolkitMarqueeTick,
            ))
        })
}
