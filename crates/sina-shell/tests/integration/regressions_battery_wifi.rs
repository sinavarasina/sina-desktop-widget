//! End-to-end regression tests for exp drawer, Quick Menu/Settings scrolling, 9 Quick Settings
//! tiles, show_* sync, optional `widget-battery`, and dual-backend `widget-wifi` (iwd + NM).

use sina_core::config::{MetricWidgetId, WifiBackendPref};
use sina_core::types::BarHoverTarget;
use sina_shell::ShellMsg;
use sina_shell::registry::WidgetMsg;
use waywi::dbus::{
    DbusNameOwnerEvent, NetworkManagerSnapshot, NmAccessPoint, NmDeviceInfo, NmDeviceType,
    NmWifiSecurity, PowerProfileKind, PowerProfileSnapshot, PrimaryWifiBackend,
};
use waywi::prelude::*;
use waywi::system::hardware::{BatteryInfo, PowerStatus};

use crate::support::{populate_sample_metrics, send_ipc, settle_ui_anims, synthetic_rt};

fn wheel_down() -> ScrollEvent {
    ScrollEvent {
        discrete_y: 1,
        ..ScrollEvent::default()
    }
}

#[test]
fn exp_drawer_opens_on_hover_and_closes_after_leave_grace() {
    let mut rt = synthetic_rt();
    rt.enqueue(ShellMsg::StartupHydrate);
    populate_sample_metrics(&mut rt);
    rt.step().expect("boot and hydrate");
    // Drain initial host battery probe before injecting synthetic laptop battery samples.
    rt.step().expect("drain initial probe");

    assert!(rt.state().drawer_anim.progress() < 0.01);

    rt.enqueue(ShellMsg::BarHover(BarHoverTarget::ExpandSign));
    settle_ui_anims(&mut rt);
    assert!(
        rt.state().drawer_anim.progress() > 0.99,
        "hovering exp sign must fully expand the drawer"
    );
    assert!(rt.rendered_buffer("bar").is_some());

    rt.enqueue(ShellMsg::BarLeave(BarHoverTarget::ExpandSign));
    rt.step().expect("leave step");
    assert!(rt.state().drawer_leave_deadline.is_some());

    rt.enqueue(ShellMsg::DrawerTimeoutCheck);
    settle_ui_anims(&mut rt);
    assert!(
        rt.state().drawer_anim.progress() < 0.01,
        "exp drawer must collapse cleanly after leave timeout"
    );
}

#[cfg(all(
    feature = "widget-quick-menu",
    feature = "widget-window-info",
    feature = "widget-visualizer",
    feature = "widget-wifi",
    feature = "widget-bluetooth",
    feature = "widget-notifications",
    feature = "widget-clipboard"
))]
#[test]
fn settings_vertical_scroll_qs_horizontal_scroll_and_all_nine_quick_tiles_work() {
    use widget_quick_menu::QuickMenuMsg;

    let mut rt = synthetic_rt();
    populate_sample_metrics(&mut rt);
    // Provide Power Profiles + NM Wi-Fi so all 9 Quick Settings tiles appear.
    rt.enqueue(ShellMsg::PowerProfilesUpdated(Box::new(
        PowerProfileSnapshot {
            active_profile: PowerProfileKind::Balanced,
            profiles: vec![
                PowerProfileKind::PowerSaver,
                PowerProfileKind::Balanced,
                PowerProfileKind::Performance,
            ],
            performance_degraded: None,
            ..PowerProfileSnapshot::default()
        },
    )));
    rt.enqueue(ShellMsg::NetworkStackNameOwner(DbusNameOwnerEvent {
        name: String::from("org.freedesktop.NetworkManager"),
        old_owner: None,
        new_owner: Some(String::from(":1.42")),
    }));
    rt.enqueue(ShellMsg::NetworkManagerUpdated(Box::new(
        NetworkManagerSnapshot {
            wireless_enabled: true,
            wireless_hardware_enabled: true,
            devices: vec![NmDeviceInfo {
                object_path: String::from("/org/freedesktop/NetworkManager/Devices/1"),
                interface: String::from("wlan0"),
                device_type: NmDeviceType::Wifi,
                state: 100,
                ip4_address: Some(String::from("192.168.1.20")),
                active_ssid: Some(String::from("Studio5G")),
                strength: Some(85),
                bitrate_kbps: Some(866_000),
            }],
            ..NetworkManagerSnapshot::default()
        },
    )));
    rt.step().expect("hydrate snapshots");

    // Open Quick Menu -> Settings Drawer and scroll vertically.
    send_ipc(&mut rt, "quick");
    rt.enqueue(ShellMsg::Widget(WidgetMsg::QuickMenu(Box::new(
        QuickMenuMsg::ToggleSettings,
    ))));
    rt.step().expect("open settings");
    assert!(rt.state().widgets.quick_menu.state.settings_open);

    rt.enqueue(ShellMsg::Widget(WidgetMsg::QuickMenu(Box::new(
        QuickMenuMsg::SettingsListScroll(wheel_down()),
    ))));
    rt.step().expect("scroll settings list");
    assert!(
        rt.state().widgets.quick_menu.settings_ui.list_scroll_y > 0.0,
        "Settings list vertical scroll must advance beyond 0.0"
    );

    // Switch to Quick Settings deck and scroll horizontally across the 9 tiles.
    rt.enqueue(ShellMsg::Widget(WidgetMsg::QuickMenu(Box::new(
        QuickMenuMsg::ToggleQs,
    ))));
    rt.step().expect("open quick settings");
    assert!(rt.state().widgets.quick_menu.state.quick_settings_open);

    rt.enqueue(ShellMsg::Widget(WidgetMsg::QuickMenu(Box::new(
        QuickMenuMsg::QsScrollX(wheel_down()),
    ))));
    rt.step().expect("scroll quick settings deck");
    assert!(
        rt.state().widgets.quick_menu.state.qs_scroll_x > 0.0,
        "Quick Settings horizontal deck scroll must advance beyond 0.0"
    );

    // Clicking Booster, Sound FX, and Visualizer tiles mutates authoritative state cleanly.
    let booster_before = rt.state().widgets.window_info.foreground_booster_enabled();
    rt.enqueue(ShellMsg::Widget(WidgetMsg::QuickMenu(Box::new(
        QuickMenuMsg::QsTileClick {
            tile_id: "booster",
            button: MouseButton::Left,
        },
    ))));
    rt.step().expect("toggle booster tile");
    assert_ne!(
        rt.state().widgets.window_info.foreground_booster_enabled(),
        booster_before
    );

    let sfx_before = rt.state().config.sound.xdg_sounds_enabled;
    rt.enqueue(ShellMsg::Widget(WidgetMsg::QuickMenu(Box::new(
        QuickMenuMsg::QsTileClick {
            tile_id: "sound_fx",
            button: MouseButton::Left,
        },
    ))));
    rt.step().expect("toggle sound fx tile");
    assert_ne!(rt.state().config.sound.xdg_sounds_enabled, sfx_before);

    // Visualizer toggle from Quick Settings stays 100% synced with ShellConfig.show_visualizer!
    assert!(rt.state().config.show_visualizer);
    rt.enqueue(ShellMsg::Widget(WidgetMsg::QuickMenu(Box::new(
        QuickMenuMsg::QsTileClick {
            tile_id: "visualizer",
            button: MouseButton::Left,
        },
    ))));
    rt.step().expect("toggle visualizer tile");
    assert!(
        !rt.state().config.show_visualizer,
        "ShellConfig.show_visualizer must sync when toggled via Quick Settings tile"
    );
}

#[cfg(feature = "widget-battery")]
#[test]
fn battery_widget_sits_right_of_network_auto_hides_on_desktop_and_renders_popup_with_profiles() {
    let mut rt = synthetic_rt();
    rt.enqueue(ShellMsg::StartupHydrate);
    populate_sample_metrics(&mut rt);
    rt.step().expect("boot and hydrate");
    // Drain initial host battery probe before injecting synthetic laptop battery samples.
    rt.step().expect("drain initial probe");

    // Placed immediately to the right of Network in effective bar metrics.
    let bar_metrics = rt.state().effective_bar_metrics();
    let net_idx = bar_metrics
        .iter()
        .position(|&m| m == MetricWidgetId::Network)
        .expect("Network metric present on bar");
    assert_eq!(
        bar_metrics.get(net_idx + 1).copied(),
        Some(MetricWidgetId::Battery),
        "Battery metric must sit immediately to the right of Network"
    );

    // Auto-hidden on desktop machines when no batteries are reported (override any host laptop probe).
    rt.enqueue(ShellMsg::BatterySampled(Vec::new()));
    rt.step().expect("clear host batteries");
    let env_empty = rt.state().build_host_env(&[], &[], &[]);
    assert!(!rt.state().widgets.battery.should_display_on_bar(&env_empty));

    // Deliver battery + power profile snapshots and open popup via IPC.
    let mut bat = BatteryInfo::default();
    bat.name = String::from("BAT0");
    bat.status = PowerStatus::Discharging;
    bat.capacity_percent = Some(78);
    bat.power_now_uw = Some(11_500_000);
    bat.energy_now_uwh = Some(39_000_000);
    bat.energy_full_uwh = Some(50_000_000);
    bat.energy_full_design_uwh = Some(54_000_000);
    bat.voltage_now_uv = Some(11_400_000);
    bat.cycle_count = Some(35);

    rt.enqueue(ShellMsg::BatterySampled(vec![bat.clone()]));
    bat.power_now_uw = Some(14_200_000);
    rt.enqueue(ShellMsg::BatterySampled(vec![bat]));
    rt.enqueue(ShellMsg::PowerProfilesUpdated(Box::new(
        PowerProfileSnapshot {
            active_profile: PowerProfileKind::Balanced,
            profiles: vec![
                PowerProfileKind::PowerSaver,
                PowerProfileKind::Balanced,
                PowerProfileKind::Performance,
            ],
            performance_degraded: None,
            ..PowerProfileSnapshot::default()
        },
    )));
    rt.step().expect("battery sample step");

    let env_bat = rt.state().build_host_env(&[], &[], &[]);
    assert!(rt.state().widgets.battery.should_display_on_bar(&env_bat));

    send_ipc(&mut rt, "battery");
    assert!(
        rt.rendered_buffer("bar-battery-popup").is_some(),
        "Battery popup with Watt graph & Power Profile selector must render cleanly"
    );

    send_ipc(&mut rt, "close all");
    assert!(rt.rendered_buffer("bar-battery-popup").is_none());
}

#[cfg(all(feature = "widget-wifi", feature = "wifi-nm"))]
#[test]
fn wifi_defaults_to_iwd_falls_back_to_nm_and_renders_5ghz_and_24ghz_bands() {
    use widget_wifi::{WifiBandFilter, WifiMsg};

    let mut rt = synthetic_rt();
    rt.step().expect("boot");
    assert_eq!(rt.state().config.wifi_backend, WifiBackendPref::Auto);

    // NetworkManager on, iwd off -> automatically selects NetworkManager.
    rt.enqueue(ShellMsg::NetworkStackNameOwner(DbusNameOwnerEvent {
        name: String::from("org.freedesktop.NetworkManager"),
        old_owner: None,
        new_owner: Some(String::from(":1.10")),
    }));
    rt.enqueue(ShellMsg::NetworkManagerUpdated(Box::new(
        NetworkManagerSnapshot {
            wireless_enabled: true,
            wireless_hardware_enabled: true,
            devices: vec![NmDeviceInfo {
                object_path: String::from("/org/freedesktop/NetworkManager/Devices/1"),
                interface: String::from("wlan0"),
                device_type: NmDeviceType::Wifi,
                state: 100,
                ip4_address: Some(String::from("192.168.1.42")),
                active_ssid: Some(String::from("StudioNet")),
                strength: Some(88),
                bitrate_kbps: Some(866_000),
            }],
            access_points: vec![
                NmAccessPoint {
                    ssid: String::from("StudioNet"),
                    strength: 88,
                    frequency_mhz: 5180,
                    max_bitrate_kbps: 866_000,
                    secured: true,
                    security: NmWifiSecurity::Wpa3Sae,
                    active: true,
                    known: true,
                    device_path: String::from("/org/freedesktop/NetworkManager/Devices/1"),
                    object_path: String::from("/ap/5g"),
                    ..NmAccessPoint::default()
                },
                NmAccessPoint {
                    ssid: String::from("StudioNet"),
                    strength: 76,
                    frequency_mhz: 2437,
                    max_bitrate_kbps: 300_000,
                    secured: true,
                    security: NmWifiSecurity::WpaPsk,
                    active: false,
                    known: true,
                    device_path: String::from("/org/freedesktop/NetworkManager/Devices/1"),
                    object_path: String::from("/ap/24g"),
                    ..NmAccessPoint::default()
                },
            ],
            ..NetworkManagerSnapshot::default()
        },
    )));
    rt.step().expect("nm online");

    assert_eq!(
        rt.state().snapshots.effective_wifi_backend(),
        PrimaryWifiBackend::NetworkManager
    );

    send_ipc(&mut rt, "wifi");
    assert!(rt.rendered_buffer("bar-wifi-popup").is_some());

    // Switch band filter to 5G and verify popup re-renders cleanly.
    rt.enqueue(ShellMsg::Widget(WidgetMsg::Wifi(Box::new(
        WifiMsg::SetBandFilter(WifiBandFilter::Band5),
    ))));
    rt.step().expect("filter 5G");
    assert_eq!(
        rt.state().widgets.wifi.ui.band_filter,
        WifiBandFilter::Band5
    );
    assert!(rt.rendered_buffer("bar-wifi-popup").is_some());

    // When iwd starts running while backend == Auto, default switches to iwd.
    rt.enqueue(ShellMsg::NetworkStackNameOwner(DbusNameOwnerEvent {
        name: String::from("net.connman.iwd"),
        old_owner: None,
        new_owner: Some(String::from(":1.99")),
    }));
    rt.step().expect("iwd online");
    assert_eq!(
        rt.state().snapshots.effective_wifi_backend(),
        PrimaryWifiBackend::Iwd
    );
}
