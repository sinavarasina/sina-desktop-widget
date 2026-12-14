//! Pointer, scroll, hover, drawer animation, and tray menu interaction tests.

use std::sync::Arc;
use std::time::{Duration, Instant};

use waywi::prelude::*;
use waywi::dbus::{BluetoothAdapter, BluetoothDevice, LogindPowerCapabilities, PowerActionSupport, TrayMenuItem, UDisksBlockDevice, UDisksDrive};

use crate::app::audio::AudioSnapshotExt;
use crate::app::Msg;
use crate::app::state::{AudioControlTarget, HoverTarget, TrayMenuPopup};
use crate::widgets::tray_menu::tray_menu_left_and_width;

use super::support::{
    make_tray_snap, maybe_dump_argb8888_ppm, populate_sample_metrics, settle_ui_anims,
    synthetic_rt,
};

#[test]
fn workspace_click_switches_active_workspace() {
    use crate::modules::left::workspaces::{hovered_workspace_tooltip, layout_accent_color};
    use crate::theme::{BLUE, GREEN, MAUVE, PEACH, TEAL};

    assert_eq!(layout_accent_color(&HyprlandLayout::Dwindle), MAUVE);
    assert_eq!(layout_accent_color(&HyprlandLayout::Master), BLUE);
    assert_eq!(layout_accent_color(&HyprlandLayout::Scrolling), TEAL);
    assert_eq!(layout_accent_color(&HyprlandLayout::Monocle), PEACH);
    assert_eq!(
        layout_accent_color(&HyprlandLayout::Custom(String::from("hy3"))),
        GREEN
    );

    let mut rt = synthetic_rt();
    rt.enqueue(Msg::TestSetWorkspaces(
        vec![
            WorkspaceInfo {
                id: WorkspaceId::new(1),
                name: String::from("1"),
                monitor: String::from("eDP-1"),
                windows: 1,
                layout: HyprlandLayout::Dwindle,
                focused: true,
                ..WorkspaceInfo::default()
            },
            WorkspaceInfo {
                id: WorkspaceId::new(2),
                name: String::from("dev"),
                monitor: String::from("eDP-1"),
                windows: 2,
                has_fullscreen: true,
                last_window_title: String::from("Firefox"),
                layout: HyprlandLayout::Master,
                focused: false,
                ..WorkspaceInfo::default()
            },
            WorkspaceInfo {
                id: WorkspaceId::new(3),
                name: String::from("3"),
                monitor: String::from("eDP-1"),
                windows: 0,
                layout: HyprlandLayout::Scrolling,
                focused: false,
                ..WorkspaceInfo::default()
            },
            WorkspaceInfo {
                id: WorkspaceId::new(0),
                address: String::from("name:code"),
                workspace_type: WorkspaceType::Named,
                name: String::from("code"),
                monitor: String::from("eDP-1"),
                windows: 1,
                last_window_title: String::from("nvim"),
                layout: HyprlandLayout::Scrolling,
                ..WorkspaceInfo::default()
            },
            WorkspaceInfo {
                id: WorkspaceId::new(0),
                address: String::from("special:magic"),
                workspace_type: WorkspaceType::Special,
                name: String::from("special:magic"),
                monitor: String::from("eDP-1"),
                windows: 1,
                last_window_title: String::from("foot"),
                layout: HyprlandLayout::Dwindle,
                ..WorkspaceInfo::default()
            },
        ],
        1,
    ));
    rt.step().unwrap();

    // Scan the unified workspace strip to hover & click inactive workspace 2 (also verifying renamed tooltip).
    let mut switched_x = None;
    for x in (100..320).step_by(4) {
        if rt.pointer_move_surface_point("bar", x as f32, 12.0) {
            rt.step().unwrap();
            if rt.state().hovered == HoverTarget::Workspace(2) {
                let tip = hovered_workspace_tooltip(rt.state()).expect("workspace 2 tooltip");
                assert!(tip.contains("Workspace 2 (dev) · master"));
                assert!(tip.contains("Windows: 2 (fullscreen)"));
                assert!(tip.contains("Last: Firefox"));
                assert!(rt.pointer_down_surface_point(
                    "bar",
                    x as f32,
                    12.0,
                    MouseButton::Left
                ));
                rt.step().unwrap();
                switched_x = Some(x as f32);
                break;
            }
        }
    }
    let ws_x = switched_x.expect("pointer hit inactive workspace 2");
    assert_eq!(rt.state().active_ws_id, 2);

    // Regression check (stuck hover bug): leaving the bar after workspace 2 transitioned from
    // inactive -> active MUST clear hover cleanly and unmount `bar-tooltip`.
    assert!(rt.pointer_leave_surface("bar"));
    rt.step().unwrap();
    assert_eq!(rt.state().hovered, HoverTarget::None);
    assert!(rt.surface_logical_size("bar-tooltip").is_none());

    // Hover active workspace 2 again, scroll to workspace 3, then leave -> hover must still clear.
    assert!(rt.pointer_move_surface_point("bar", ws_x, 12.0));
    rt.step().unwrap();
    assert_eq!(rt.state().hovered, HoverTarget::Workspace(2));
    assert!(rt.scroll_surface_point("bar", ws_x, 12.0, (0.0, 15.0), (0, 1)));
    rt.step().unwrap();
    assert_eq!(rt.state().active_ws_id, 3);
    assert!(rt.pointer_leave_surface("bar"));
    rt.step().unwrap();
    assert_eq!(rt.state().hovered, HoverTarget::None);

    // Middle-clicking the workspace strip returns to the previous workspace (3 -> 2).
    assert!(rt.pointer_down_surface_point("bar", ws_x, 12.0, MouseButton::Middle));
    rt.step().unwrap();
    assert_eq!(rt.state().active_ws_id, 2);

    // Named workspace tooltip formats cleanly using its stable key.
    let named_key = crate::modules::left::workspaces::workspace_stable_key(
        rt.state()
            .workspaces
            .iter()
            .find(|w| w.is_named())
            .expect("named workspace"),
    );
    rt.enqueue(Msg::Hover(HoverTarget::NamedWs(named_key)));
    rt.step().unwrap();
    let named_tip = hovered_workspace_tooltip(rt.state()).expect("named workspace tooltip");
    assert!(named_tip.contains("Workspace code · scrolling"));
    assert!(named_tip.contains("Last: nvim"));

    // Destroying a hovered workspace clears stale hover cleanly.
    rt.enqueue(Msg::TestSetWorkspaces(
        vec![WorkspaceInfo {
            id: WorkspaceId::new(2),
            name: String::from("2"),
            focused: true,
            ..WorkspaceInfo::default()
        }],
        2,
    ));
    rt.step().unwrap();
    assert_eq!(rt.state().hovered, HoverTarget::None);

    // Special workspace toggle tracks active_special cleanly without disturbing active_ws_id.
    rt.enqueue(Msg::ToggleSpecialWorkspace(String::from("special:magic")));
    rt.step().unwrap();
    assert_eq!(rt.state().active_special.as_deref(), Some("special:magic"));
    assert_eq!(rt.state().active_ws_id, 2);
}

#[test]
fn audio_scroll_up_increases_and_down_decreases() {
    let mut rt = synthetic_rt();
    rt.enqueue(Msg::AudioUpdated(Arc::new(AudioSnapshot {
        default_sink_id: Some(1),
        sinks: vec![AudioDevice {
            id: 1,
            name: String::from("alsa_output.pci-0000_0c_00.6.analog-stereo"),
            description: String::from("Ryzen HD Audio Controller Line Out"),
            is_default: true,
            volume: AudioVolume {
                linear: 0.50,
                ..AudioVolume::default()
            },
            ..AudioDevice::default()
        }],
        default_source_id: Some(2),
        sources: vec![AudioDevice {
            id: 2,
            name: String::from("alsa_input.pci-0000_0c_00.6.analog-stereo"),
            description: String::from("Ryzen HD Audio Controller Line In"),
            is_default: true,
            volume: AudioVolume {
                linear: 0.00,
                ..AudioVolume::default()
            },
            ..AudioDevice::default()
        }],
        ..AudioSnapshot::default()
    })));
    rt.step().unwrap();

    let scroll = |delta_y: f32, discrete_y: i32| {
        Msg::AudioScroll(ScrollEvent {
            position: Point::new(1650.logical_px(), 12.logical_px()),
            local_position: Point::new(10.logical_px(), 12.logical_px()),
            delta_x: 0.logical_px(),
            delta_y: delta_y.logical_px(),
            discrete_x: 0,
            discrete_y,
            modifiers: Modifiers::empty(),
            ..ScrollEvent::default()
        })
    };

    // Wayland scroll UP -> delta_y < 0 / discrete_y < 0 => volume must INCREASE.
    rt.enqueue(scroll(-1.0, -1));
    rt.step().unwrap();
    let up_vol = rt
        .state()
        .audio
        .as_ref()
        .unwrap()
        .target_volume(false)
        .unwrap()
        .linear;
    assert!((up_vol - 0.51).abs() < 1e-4, "expected 0.51, got {up_vol}");

    // Wayland scroll DOWN -> delta_y > 0 / discrete_y > 0 => volume must DECREASE.
    rt.enqueue(scroll(1.0, 1));
    rt.enqueue(scroll(1.0, 1));
    rt.step().unwrap();
    let down_vol = rt
        .state()
        .audio
        .as_ref()
        .unwrap()
        .target_volume(false)
        .unwrap()
        .linear;
    assert!(
        (down_vol - 0.49).abs() < 1e-4,
        "expected 0.49, got {down_vol}"
    );

    // Middle click switches active target to Source (mic), and scroll adjusts source_linear.
    rt.enqueue(Msg::AudioPointerDown(PointerEvent {
        position: Point::new(1650.logical_px(), 12.logical_px()),
        local_position: Point::new(10.logical_px(), 12.logical_px()),
        button: Some(MouseButton::Middle),
        modifiers: Modifiers::empty(),
    }));
    rt.step().unwrap();
    assert_eq!(rt.state().audio_target, AudioControlTarget::Source);

    rt.enqueue(scroll(-1.0, -1));
    rt.step().unwrap();
    let src_vol = rt.state().audio.as_ref().unwrap().target_volume(true).expect("source volume").linear;
    assert!(
        (src_vol - 0.01).abs() < 1e-4,
        "expected 0.01, got {src_vol}"
    );
}

#[test]
fn clock_interactions_toggle_alt_format_calendar_mode_and_scroll_month() {
    let mut rt = synthetic_rt();
    assert!(!rt.state().clock_alt);
    // Hovering Clock does NOT open the calendar anymore; it reveals the Clock Menu button instead.
    assert!(rt.pointer_move_surface_point("bar", 1895.0, 12.0));
    rt.step().unwrap();
    assert_eq!(rt.state().hovered, HoverTarget::Clock);
    assert!(rt.state().clock_menu_anim.is_open());
    assert!(!rt.state().calendar_open);
    assert_eq!(
        rt.surface_count(),
        1,
        "hovering clock must not open calendar automatically"
    );

    // Middle-click on Clock opens the sharp calendar popup with click-outside backdrop + reveal.
    assert!(rt.pointer_down_surface_point("bar", 1895.0, 12.0, MouseButton::Middle));
    rt.step().unwrap();
    assert!(rt.state().calendar_open);
    assert_eq!(rt.surface_count(), 2, "calendar popup opens on middle-click");

    let (month_w, month_h) = crate::widgets::calendar::calendar_card_dimensions(false);
    assert!(month_w < 320.0 && month_h < 260.0);

    assert!(rt.pointer_down_surface_point("bar", 1895.0, 12.0, MouseButton::Left));
    rt.step().unwrap();
    assert!(rt.state().clock_alt);

    assert!(rt.pointer_down_surface_point("bar", 1895.0, 12.0, MouseButton::Right));
    rt.step().unwrap();
    assert!(rt.state().cal_year_mode);
    let (year_w, year_h) = crate::widgets::calendar::calendar_card_dimensions(true);
    assert!(year_w > 550.0 && year_h > 450.0);

    // Toggling back from year -> month restores single-month card dimensions immediately.
    assert!(rt.pointer_down_surface_point("bar", 1895.0, 12.0, MouseButton::Right));
    rt.step().unwrap();
    assert!(!rt.state().cal_year_mode);

    rt.enqueue(Msg::ClockScroll(ScrollEvent {
        position: Point::new(1895.logical_px(), 12.logical_px()),
        local_position: Point::new(10.logical_px(), 12.logical_px()),
        delta_x: 0.logical_px(),
        delta_y: (-1.0).logical_px(),
        discrete_x: 0,
        discrete_y: -1,
        modifiers: Modifiers::empty(),
        ..ScrollEvent::default()
    }));
    rt.step().unwrap();
    assert_eq!(rt.state().cal_month_offset, 1);

    rt.enqueue(Msg::CalendarResetToday);
    rt.step().unwrap();
    assert_eq!(rt.state().cal_month_offset, 0);

    // Clicking outside on the transparent backdrop closes the calendar popup.
    assert!(rt.pointer_down_surface_point("bar-calendar-popup", 20.0, 400.0, MouseButton::Left));
    rt.step().unwrap();
    assert!(!rt.state().calendar_open);
}

#[test]
fn clock_hover_reveals_menu_and_opens_quick_status_with_sprite_and_power_strip() {
    let mut rt = synthetic_rt();
    // Sprite assets stay lazy (not decoded) until the Quick Status popup is opened.
    assert!(rt.state().quick_menu.sprite_assets.is_none());

    // Hovering Clock animates the Powerline menu button open.
    assert!(rt.pointer_move_surface_point("bar", 1895.0, 12.0));
    rt.step().unwrap();
    assert!(rt.state().clock_menu_anim.is_open());
    settle_ui_anims(&mut rt);
    assert!((rt.state().clock_menu_anim.progress() - 1.0).abs() < 1e-4);

    // Populate real logind capabilities and click the Clock Menu button.
    let mut caps = LogindPowerCapabilities::default();
    caps.power_off = PowerActionSupport::Yes;
    caps.reboot = PowerActionSupport::Yes;
    caps.reboot_to_firmware_setup = PowerActionSupport::Challenge;
    caps.suspend = PowerActionSupport::Yes;
    caps.hibernate = PowerActionSupport::NotAvailable;
    caps.hybrid_sleep = PowerActionSupport::NotAvailable;
    caps.suspend_then_hibernate = PowerActionSupport::NotAvailable;
    caps.soft_reboot = PowerActionSupport::Yes;
    caps.halt = PowerActionSupport::No;
    let mut snap = LogindSnapshot::default();
    snap.power_capabilities = caps;
    rt.enqueue(Msg::LogindEvent(LogindEvent::Snapshot(Box::new(snap))));
    rt.enqueue(Msg::ClockMenuClick);
    settle_ui_anims(&mut rt);

    assert!(rt.state().quick_menu.is_popup_visible());
    assert!(
        rt.state().quick_menu.sprite_assets.is_some(),
        "Yuki Nagato layered sprite must lazily decode on first open"
    );
    assert!(rt.rendered_buffer("bar-quick-menu").is_some());

    // Clicking the sprite toggles gaze and starts a one-shot mouth reaction.
    rt.enqueue(Msg::QuickMenuSpriteClick);
    rt.step().unwrap();
    assert_eq!(
        rt.state().quick_menu.gaze,
        crate::app::quick_menu::YukiGaze::SideGlanceViewer
    );
    assert!(rt.state().quick_menu.mouth_reacting);
    rt.enqueue(Msg::QuickMenuSpriteReactEnd);
    rt.step().unwrap();
    assert!(!rt.state().quick_menu.mouth_reacting);

    // Scrolling on the sprite cycles 21_profile (0) -> 20_3q (1) -> 19_front (2) -> 21_profile (0)
    // and evicts the outgoing pose's decoded RGBA8 pixels immediately.
    let pose0_base = rt.state().quick_menu.sprite_assets.as_ref().unwrap().base;
    assert_eq!(rt.state().quick_menu.sprite_pose_idx, 0);
    let scroll_down = ScrollEvent {
        position: Point::ZERO,
        local_position: Point::ZERO,
        delta_x: 0.logical_px(),
        delta_y: 15.logical_px(),
        discrete_x: 0,
        discrete_y: 1,
        modifiers: Modifiers::empty(),
        ..ScrollEvent::default()
    };
    rt.enqueue(Msg::QuickMenuSpriteScroll(scroll_down));
    rt.step().unwrap();
    assert_eq!(rt.state().quick_menu.sprite_pose_idx, 1);
    assert!(!rt.asset_pixels_resident(pose0_base));
    assert!(rt.rendered_buffer("bar-quick-menu").is_some());

    rt.enqueue(Msg::QuickMenuSpriteScroll(scroll_down));
    rt.step().unwrap();
    assert_eq!(rt.state().quick_menu.sprite_pose_idx, 2);
    assert!(rt.rendered_buffer("bar-quick-menu").is_some());

    rt.enqueue(Msg::QuickMenuSpriteScroll(scroll_down));
    rt.step().unwrap();
    assert_eq!(rt.state().quick_menu.sprite_pose_idx, 0);

    // Toggling the Power icon opens the minimalist icon-only power strip.
    rt.enqueue(Msg::QuickMenuTogglePower);
    rt.step().unwrap();
    assert!(rt.state().quick_menu.power_menu_open);
    assert_eq!(rt.state().quick_menu.supported_power_actions().len(), 6);
    assert!(rt.rendered_buffer("bar-quick-menu").is_some());

    // Clicking any power action starts a 3-second cancelable countdown instead of running immediately.
    rt.enqueue(Msg::QuickMenuPowerAction(
        crate::app::quick_menu::PowerAction::Reboot,
    ));
    rt.step().unwrap();
    assert_eq!(
        rt.state().quick_menu.pending_power,
        Some(crate::app::quick_menu::PendingPowerAction {
            action: crate::app::quick_menu::PowerAction::Reboot,
            seconds_left: 3,
        })
    );
    assert!(rt.rendered_buffer("bar-quick-menu").is_some());

    rt.enqueue(Msg::QuickMenuPowerTick);
    rt.step().unwrap();
    assert_eq!(
        rt.state()
            .quick_menu
            .pending_power
            .map(|p| p.seconds_left),
        Some(2)
    );

    // Clicking Cancel aborts the scheduled power action safely.
    rt.enqueue(Msg::QuickMenuCancelPower);
    rt.step().unwrap();
    assert!(rt.state().quick_menu.pending_power.is_none());

    // Closing collapses the popup cleanly.
    rt.enqueue(Msg::CloseQuickMenu);
    settle_ui_anims(&mut rt);
    assert!(!rt.state().quick_menu.is_popup_visible());
}

#[test]
fn expandable_mon_drawer_animates_open_and_closed_on_hover() {
    let mut rt = synthetic_rt();
    populate_sample_metrics(&mut rt);
    rt.enqueue(Msg::Hover(HoverTarget::ExpandSign));
    rt.step().unwrap();
    assert!(rt.state().drawer_anim.is_open());
    settle_ui_anims(&mut rt);
    assert!((rt.state().drawer_anim.progress() - 1.0).abs() < 1e-4);

    if let Some(buf) = rt.rendered_buffer("bar") {
        maybe_dump_argb8888_ppm("bar_drawer_open", 1920, 24, buf);
    }

    // Switching hover directly from ExpandSign to Disk must keep drawer open!
    rt.enqueue(Msg::Leave(HoverTarget::ExpandSign));
    rt.enqueue(Msg::Hover(HoverTarget::Disk));
    rt.step().unwrap();
    assert!(rt.state().drawer_anim.is_open());

    // Leaving drawer schedules the grace timer cleanly; step first, then advance past 125ms.
    rt.enqueue(Msg::Leave(HoverTarget::Disk));
    rt.step().unwrap();
    rt.step_at(Instant::now() + Duration::from_millis(200))
        .unwrap();
    assert!(!rt.state().drawer_anim.is_open());
    settle_ui_anims(&mut rt);
    assert!(rt.state().drawer_anim.progress() <= 1e-4);
}

#[test]
fn tray_deduplicates_aliases_and_tray_menu_highlights_hovered_items() {
    let mut rt = synthetic_rt();
    rt.enqueue(Msg::TrayEvent(Box::new(TrayEvent::ItemRegistered(
        make_tray_snap(":1.193"),
    ))));
    rt.enqueue(Msg::TrayEvent(Box::new(TrayEvent::ItemRegistered(
        make_tray_snap(":1.19"),
    ))));
    rt.step().unwrap();
    assert_eq!(rt.state().tray_items.len(), 1);

    // Open tray menu anchored under click at x = 1580.
    let menu = TrayMenuPopup {
        service: String::from(":1.193/StatusNotifierItem"),
        bus_name: String::from(":1.193"),
        menu_path: String::from("/MenuBar"),
        anchor_x: 1580.0,
        items: vec![
            TrayMenuItem {
                id: 1,
                label: String::from("Keyboard - English (US)"),
                enabled: true,
                visible: true,
                is_separator: false,
                toggle_type: Some(String::from("radio")),
                toggle_state: 1,
                children: Vec::new(),
            },
            TrayMenuItem {
                id: 2,
                label: String::from("Mozc"),
                enabled: true,
                visible: true,
                is_separator: false,
                toggle_type: None,
                toggle_state: 0,
                children: Vec::new(),
            },
            TrayMenuItem {
                id: 3,
                label: String::new(),
                enabled: true,
                visible: true,
                is_separator: true,
                toggle_type: None,
                toggle_state: 0,
                children: Vec::new(),
            },
            TrayMenuItem {
                id: 4,
                label: String::from("Restart"),
                enabled: true,
                visible: true,
                is_separator: false,
                toggle_type: None,
                toggle_state: 0,
                children: vec![TrayMenuItem {
                    id: 41,
                    label: String::from("Soft Restart"),
                    enabled: true,
                    visible: true,
                    is_separator: false,
                    toggle_type: None,
                    toggle_state: 0,
                    children: Vec::new(),
                }],
            },
        ],
        submenu_stack: Vec::new(),
        pending_submenu_parent: None,
    };
    let (left, width) = tray_menu_left_and_width(&menu, rt.state().bar_width);
    assert!(
        (left + width * 0.5 - 1580.0).abs() < 2.0,
        "menu must center under click x=1580: left={left}, width={width}"
    );
    rt.enqueue(Msg::TestSetTrayMenu(menu));
    rt.step().unwrap();
    assert_eq!(rt.surface_count(), 2);

    // Move pointer onto item 2 inside the anchored sharp tray menu card and verify hover highlight.
    let before = rt.rendered_buffer("bar-tray-menu").unwrap().to_vec();
    let item2_x = left + 60.0;
    let item2_y = crate::theme::POPUP_TOP_MARGIN + 38.0;
    assert!(rt.pointer_move_surface_point("bar-tray-menu", item2_x, item2_y));
    rt.step().unwrap();
    assert_eq!(rt.state().hovered, HoverTarget::TrayMenuItem(2));

    let after = rt.rendered_buffer("bar-tray-menu").unwrap();
    assert_ne!(
        before.as_slice(),
        after,
        "hovering menu row must highlight row background"
    );
    // SURFACE0 in little-endian ARGB8888 is [B=68, G=50, R=49, A=255].
    let has_surface0 = after.as_chunks::<4>().0.contains(&[68, 50, 49, 255]);
    assert!(
        has_surface0,
        "hovered tray menu row must paint SURFACE0 highlight"
    );

    // Clicking an item with children navigates into the submenu, and Back returns cleanly.
    rt.enqueue(Msg::TrayMenuClick { item_id: 4 });
    rt.step().unwrap();
    assert_eq!(
        rt.state().tray_menu.as_ref().and_then(|m| m.active_submenu_title()),
        Some("Restart")
    );
    rt.enqueue(Msg::TrayMenuBack);
    rt.step().unwrap();
    assert!(
        rt.state()
            .tray_menu
            .as_ref()
            .and_then(|m| m.active_submenu_title())
            .is_none()
    );

    // Clicking outside on the transparent backdrop closes the tray menu.
    assert!(rt.pointer_down_surface_point("bar-tray-menu", 20.0, 400.0, MouseButton::Left));
    rt.step().unwrap();
    assert!(rt.state().tray_menu.is_none());
}

#[test]
fn bluetooth_device_menu_keeps_name_marquee_and_renders_colored_action_buttons() {
    let mut rt = synthetic_rt();
    rt.enqueue(Msg::BluetoothUpdated(BluetoothSnapshot {
        adapters: vec![BluetoothAdapter {
            object_path: String::from("/org/bluez/hci0"),
            powered: true,
            ..BluetoothAdapter::default()
        }],
        devices: vec![BluetoothDevice {
            object_path: String::from("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF"),
            adapter_path: String::from("/org/bluez/hci0"),
            alias: String::from("LG V60 DS ThinQ"),
            paired: true,
            ..BluetoothDevice::default()
        }],
    }));
    rt.step().unwrap();

    // Open the popup the same way a bar-icon left-click does, and let the
    // open animation finish so the whole card is visible for rendering.
    rt.enqueue(Msg::BtBarPointerDown(PointerEvent {
        position: Point::new(1500.logical_px(), 12.logical_px()),
        local_position: Point::ZERO,
        button: Some(MouseButton::Left),
        modifiers: Modifiers::empty(),
    }));
    rt.step().unwrap();
    assert!(rt.state().bt_ui.is_popup_open());
    settle_ui_anims(&mut rt);

    // Right-click the device row: the context menu must open...
    let dev_path = rt.state().bluetooth.devices[0].object_path.clone();
    rt.enqueue(Msg::BtDevicePointerDown {
        path: dev_path.clone(),
        ev: PointerEvent {
            position: Point::new(1400.logical_px(), 60.logical_px()),
            local_position: Point::ZERO,
            button: Some(MouseButton::Right),
            modifiers: Modifiers::empty(),
        },
    });
    rt.step().unwrap();
    assert_eq!(
        rt.state().bt_ui.menu_path.as_deref(),
        Some(dev_path.as_str())
    );
    rt.step().unwrap();

    // ...and a second right-click on the menu card must collapse it back to the row.
    rt.enqueue(Msg::BtDevicePointerDown {
        path: dev_path.clone(),
        ev: PointerEvent {
            position: Point::new(1400.logical_px(), 60.logical_px()),
            local_position: Point::ZERO,
            button: Some(MouseButton::Right),
            modifiers: Modifiers::empty(),
        },
    });
    rt.step().unwrap();
    assert_eq!(rt.state().bt_ui.menu_path, None);

    // Re-open and verify the rendered card keeps the device name visible and paints
    // the accent-framed action buttons: Connect (green) and Forget (red) are unique
    // colors in the popup, so finding their pixels proves the buttons are on screen.
    rt.enqueue(Msg::BtDevicePointerDown {
        path: dev_path,
        ev: PointerEvent {
            position: Point::new(1400.logical_px(), 60.logical_px()),
            local_position: Point::ZERO,
            button: Some(MouseButton::Right),
            modifiers: Modifiers::empty(),
        },
    });
    rt.step().unwrap();
    rt.step().unwrap();

    let buf = rt
        .rendered_buffer("bar-bluetooth-popup")
        .expect("bluetooth popup renders headless");
    let sz = rt.surface_logical_size("bar-bluetooth-popup").unwrap();
    let width = sz.width.get().round() as usize;
    let height = sz.height.get().round() as usize;
    assert_eq!(buf.len(), width * height * 4);
    maybe_dump_argb8888_ppm("bt_device_menu", width as u32, height as u32, buf);

    let near = |px: &[u8; 4], rgb: [u8; 3], tol: i16| {
        (i16::from(px[2]) - i16::from(rgb[0])).abs() <= tol
            && (i16::from(px[1]) - i16::from(rgb[1])).abs() <= tol
            && (i16::from(px[0]) - i16::from(rgb[2])).abs() <= tol
            && px[3] == 255
    };
    let has_color = |rgb: [u8; 3]| buf.as_chunks::<4>().0.iter().any(|px| near(px, rgb, 12));
    assert!(
        has_color([166, 227, 161]),
        "green Connect/Pai button must render inside the popup"
    );
    assert!(
        has_color([243, 139, 168]),
        "red Forget button must render inside the popup"
    );

    // The menu card must keep the scrolling device name visible: scan the first card
    // region for TEXT-colored pixels (no other popup text uses pure TEXT on MANTLE).
    // Card geometry at full ease: popup y = BAR_HEIGHT - 8 + 18 = 34, header 34px,
    // separator 1px, list padding 6px, so the first row spans y = 75..113.
    let left_x = rt.state().bt_ui.popup_left_x.round() as usize;
    let name_visible = buf
        .as_chunks::<4>()
        .0 // little-endian ARGB8888: [B, G, R, A]
        .iter()
        .enumerate()
        .any(|(i, px)| {
            let x = i % width;
            let y = i / width;
            (75..=112).contains(&y)
                && (left_x + 10..left_x + 106).contains(&x)
                && near(px, [205, 214, 244], 10)
        });
    assert!(
        name_visible,
        "device name must stay visible inside the menu card"
    );
}

#[test]
fn mixer_popup_bar_click_opens_right_click_mutes_and_tracks_set_volume() {
    use waywi::audio::AudioStream;

    let mut rt = synthetic_rt();
    rt.enqueue(Msg::AudioUpdated(Arc::new(AudioSnapshot {
        default_sink_id: Some(1),
        sinks: vec![AudioDevice {
            id: 1,
            name: String::from("alsa_output.pci-0000_00_1f.3"),
            description: String::from("Built-in Audio Analog Stereo"),
            is_default: true,
            volume: AudioVolume {
                linear: 0.50,
                ..AudioVolume::default()
            },
            ..AudioDevice::default()
        }],
        streams: vec![AudioStream {
            id: 7,
            direction: AudioDirection::Output,
            name: String::from("Firefox"),
            device_id: Some(1),
            volume: AudioVolume {
                linear: 0.40,
                ..AudioVolume::default()
            },
            ..AudioStream::default()
        }],
        ..AudioSnapshot::default()
    })));
    rt.step().unwrap();
    assert!(!rt.state().audio_ui.is_popup_visible());

    // Left-click on the volume module opens the mixer popup anchored to the module.
    rt.enqueue(Msg::MixerBarPointerDown(PointerEvent {
        position: Point::new(1650.logical_px(), 12.logical_px()),
        local_position: Point::ZERO,
        button: Some(MouseButton::Left),
        modifiers: Modifiers::empty(),
    }));
    rt.step().unwrap();
    assert!(rt.state().audio_ui.is_popup_open());
    assert!(rt.state().audio_ui.popup_left_x > 8.0);

    // Right-click on the module toggles mute for the controlled target (sink).
    rt.enqueue(Msg::MixerBarPointerDown(PointerEvent {
        position: Point::new(1650.logical_px(), 12.logical_px()),
        local_position: Point::ZERO,
        button: Some(MouseButton::Right),
        modifiers: Modifiers::empty(),
    }));
    rt.step().unwrap();
    assert!(rt
        .state()
        .audio
        .as_ref()
        .unwrap()
        .target_volume(false)
        .unwrap()
        .muted);
    rt.enqueue(Msg::MixerBarPointerDown(PointerEvent {
        position: Point::new(1650.logical_px(), 12.logical_px()),
        local_position: Point::ZERO,
        button: Some(MouseButton::Right),
        modifiers: Modifiers::empty(),
    }));
    rt.step().unwrap();
    assert!(!rt
        .state()
        .audio
        .as_ref()
        .unwrap()
        .target_volume(false)
        .unwrap()
        .muted);

    let scroll_on_master = |delta_y: f32, discrete_y: i32| {
        Msg::MixerMasterScroll(ScrollEvent {
            position: Point::new(1700.logical_px(), 60.logical_px()),
            local_position: Point::ZERO,
            delta_x: 0.logical_px(),
            delta_y: delta_y.logical_px(),
            discrete_x: 0,
            discrete_y,
            modifiers: Modifiers::empty(),
            ..ScrollEvent::default()
        })
    };

    // Scroll up on the master track raises the sink volume (same 0.01 step as the bar module).
    rt.enqueue(scroll_on_master(-1.0, -1));
    rt.step().unwrap();
    let vol = rt
        .state()
        .audio
        .as_ref()
        .unwrap()
        .target_volume(false)
        .unwrap()
        .linear;
    assert!((vol - 0.51).abs() < 1e-4, "expected 0.51, got {vol}");

    // Clicking the middle of the master track pins the volume at exactly 50%.
    rt.enqueue(Msg::MixerMasterSeekClick(PointerEvent {
        position: Point::new(1700.logical_px(), 60.logical_px()),
        local_position: Point::new(
            (crate::theme::MIXER_TRACK_WIDTH / 2.0).logical_px(),
            3.logical_px(),
        ),
        button: Some(MouseButton::Left),
        modifiers: Modifiers::empty(),
    }));
    rt.step().unwrap();
    let vol = rt
        .state()
        .audio
        .as_ref()
        .unwrap()
        .target_volume(false)
        .unwrap()
        .linear;
    assert!((vol - 0.50).abs() < 1e-4, "expected 0.50, got {vol}");

    // Per-app stream: scroll adjusts and click pins row volume.
    rt.enqueue(Msg::MixerStreamScroll {
        id: 7,
        sc: ScrollEvent {
            position: Point::new(1700.logical_px(), 120.logical_px()),
            local_position: Point::ZERO,
            delta_x: 0.logical_px(),
            delta_y: 1.logical_px(),
            discrete_x: 0,
            discrete_y: 1,
            modifiers: Modifiers::empty(),
            ..ScrollEvent::default()
        },
    });
    rt.step().unwrap();
    let row_vol = rt
        .state()
        .audio
        .as_ref()
        .and_then(|a| a.playback_streams().find(|s| s.id == 7))
        .unwrap()
        .volume
        .linear
        * 100.0;
    assert!((row_vol - 39.0).abs() < 1e-3, "expected 39%, got {row_vol}");

    rt.enqueue(Msg::MixerStreamSeekClick {
        id: 7,
        ev: PointerEvent {
            position: Point::new(1700.logical_px(), 120.logical_px()),
            local_position: Point::new(
                (crate::theme::MIXER_TRACK_WIDTH / 4.0).logical_px(),
                3.logical_px(),
            ),
            button: Some(MouseButton::Left),
            modifiers: Modifiers::empty(),
        },
    });
    rt.step().unwrap();
    let row_vol = rt
        .state()
        .audio
        .as_ref()
        .and_then(|a| a.playback_streams().find(|s| s.id == 7))
        .unwrap()
        .volume
        .linear
        * 100.0;
    assert!((row_vol - 25.0).abs() < 1e-3, "expected 25%, got {row_vol}");

    // Let the open animation finish, then render the popup headless.
    settle_ui_anims(&mut rt);
    let buf = rt
        .rendered_buffer("bar-mixer-popup")
        .expect("mixer popup renders headless");
    let sz = rt.surface_logical_size("bar-mixer-popup").unwrap();
    let width = sz.width.get().round() as usize;
    let height = sz.height.get().round() as usize;
    assert_eq!(buf.len(), width * height * 4);
    maybe_dump_argb8888_ppm("mixer_popup", width as u32, height as u32, buf);

    // MAUVE fill pixels prove the master fill and app-row tracks render.
    let near = |px: &[u8; 4], rgb: [u8; 3], tol: i16| {
        (i16::from(px[2]) - i16::from(rgb[0])).abs() <= tol
            && (i16::from(px[1]) - i16::from(rgb[1])).abs() <= tol
            && (i16::from(px[0]) - i16::from(rgb[2])).abs() <= tol
            && px[3] == 255
    };
    assert!(
        buf.as_chunks::<4>()
            .0
            .iter()
            .any(|px| near(px, [203, 166, 247], 12)),
        "mauve volume fill must render inside the popup"
    );

    // Closing collapses back to the bar only.
    rt.enqueue(Msg::CloseMixerPopup);
    settle_ui_anims(&mut rt);
    assert!(!rt.state().audio_ui.is_popup_visible());
}

#[test]
fn disk_popup_mounts_cycles_middle_click_luks_unlock_and_pending_animation() {
    use std::path::PathBuf;
    use waywi::system::{ByteSize, DiskMount, DiskSnapshot};

    let mut rt = synthetic_rt();
    rt.step().unwrap();

    rt.enqueue(Msg::DiskSampled(DiskSnapshot {
        mounts: vec![
            DiskMount {
                device: String::from("/dev/nvme0n1p2"),
                mount_point: PathBuf::from("/"),
                fs_type: String::from("btrfs"),
                total: ByteSize::from_bytes(500_000_000_000),
                available: ByteSize::from_bytes(350_000_000_000),
                free: ByteSize::from_bytes(350_000_000_000),
                used: ByteSize::from_bytes(150_000_000_000),
            },
            DiskMount {
                device: String::from("/dev/sdb1"),
                mount_point: PathBuf::from("/run/media/sina/Ventoy"),
                fs_type: String::from("exfat"),
                total: ByteSize::from_bytes(64_000_000_000),
                available: ByteSize::from_bytes(44_000_000_000),
                free: ByteSize::from_bytes(44_000_000_000),
                used: ByteSize::from_bytes(20_000_000_000),
            },
        ],
        io: Vec::new(),
        total_read_rate: waywi::system::DataRate::from_bytes_per_sec(1_048_576.0),
        total_write_rate: waywi::system::DataRate::from_bytes_per_sec(524_288.0),
        timestamp: Instant::now(),
    }));
    rt.enqueue(Msg::UDisksUpdated(UDisksSnapshot {
        drives: vec![UDisksDrive {
            object_path: String::from("/org/freedesktop/UDisks2/drives/SanDisk_Ultra"),
            id: String::from("SanDisk_Ultra"),
            vendor: String::from("SanDisk"),
            model: String::from("Ultra USB 3.0"),
            serial: String::from("1234"),
            size_bytes: 64_000_000_000,
            connection_bus: String::from("usb"),
            media: String::from("thumb"),
            removable: true,
            media_removable: true,
            media_available: true,
            ejectable: true,
            can_power_off: true,
            optical: false,
            ..UDisksDrive::default()
        }],
        block_devices: vec![
            UDisksBlockDevice {
                object_path: String::from("/org/freedesktop/UDisks2/block_devices/sdb1"),
                device: String::from("/dev/sdb1"),
                preferred_device: String::from("/dev/sdb1"),
                drive_path: Some(String::from(
                    "/org/freedesktop/UDisks2/drives/SanDisk_Ultra",
                )),
                crypto_backing_device: None,
                id_usage: String::from("filesystem"),
                id_type: String::from("exfat"),
                id_label: String::from("Ventoy"),
                id_uuid: String::from("ABCD-1234"),
                size_bytes: 64_000_000_000,
                read_only: false,
                hint_system: false,
                hint_ignore: false,
                hint_auto: true,
                is_partition: true,
                is_partition_table: false,
                has_filesystem: true,
                is_encrypted: false,
                cleartext_device: None,
                mount_points: Vec::new(),
            },
            UDisksBlockDevice {
                object_path: String::from("/org/freedesktop/UDisks2/block_devices/sdc1"),
                device: String::from("/dev/sdc1"),
                preferred_device: String::from("/dev/sdc1"),
                drive_path: Some(String::from(
                    "/org/freedesktop/UDisks2/drives/SanDisk_Ultra",
                )),
                crypto_backing_device: None,
                id_usage: String::from("crypto"),
                id_type: String::from("crypto_LUKS"),
                id_label: String::from("Vault"),
                id_uuid: String::from("LUKS-9999"),
                size_bytes: 32_000_000_000,
                read_only: false,
                hint_system: false,
                hint_ignore: false,
                hint_auto: true,
                is_partition: true,
                is_partition_table: false,
                has_filesystem: false,
                is_encrypted: true,
                cleartext_device: None,
                mount_points: Vec::new(),
            },
            UDisksBlockDevice {
                object_path: String::from("/org/freedesktop/UDisks2/block_devices/nvme0n1p4"),
                device: String::from("/dev/nvme0n1p4"),
                preferred_device: String::from("/dev/nvme0n1p4"),
                drive_path: None,
                crypto_backing_device: None,
                id_usage: String::from("filesystem"),
                id_type: String::from("btrfs"),
                id_label: String::from("ROOT"),
                id_uuid: String::from("ROOT-0001"),
                size_bytes: 500_000_000_000,
                read_only: false,
                hint_system: true,
                hint_ignore: false,
                hint_auto: false,
                is_partition: true,
                is_partition_table: false,
                has_filesystem: true,
                is_encrypted: false,
                cleartext_device: None,
                mount_points: vec![String::from("/")],
            },
            UDisksBlockDevice {
                object_path: String::from("/org/freedesktop/UDisks2/block_devices/sda1"),
                device: String::from("/dev/sda1"),
                preferred_device: String::from("/dev/sda1"),
                drive_path: None,
                crypto_backing_device: None,
                id_usage: String::from("filesystem"),
                id_type: String::from("ext4"),
                id_label: String::from("AlterSSD"),
                id_uuid: String::from("DATA-0002"),
                size_bytes: 120_000_000_000,
                read_only: false,
                hint_system: true,
                hint_ignore: false,
                hint_auto: false,
                is_partition: true,
                is_partition_table: false,
                has_filesystem: true,
                is_encrypted: false,
                cleartext_device: None,
                mount_points: vec![String::from("/AlterSSD")],
            },
        ],
    }));
    rt.step().unwrap();

    // Core OS system partitions (`ROOT` @ `/`) are separated from user/data drives (`sdb1`, `sdc1`, `AlterSSD`)
    // and hidden by default until `Msg::DiskToggleSystem` is triggered.
    let user_blocks = crate::app::disk::DiskUiState::user_blocks(&rt.state().udisks);
    let sys_blocks = crate::app::disk::DiskUiState::system_blocks(&rt.state().udisks);
    assert_eq!(user_blocks.len(), 3);
    assert_eq!(sys_blocks.len(), 1);
    assert_eq!(sys_blocks[0].id_label, "ROOT");
    assert!(!rt.state().disk_ui.show_system);

    rt.enqueue(Msg::DiskToggleSystem);
    rt.enqueue(Msg::DiskMarqueeTick);
    rt.step().unwrap();
    assert!(rt.state().disk_ui.show_system);
    assert_eq!(rt.state().disk_ui.marquee_tick, 1);

    // Middle-click on the Disk bar module cycles the displayed mount from `/` to `/run/media/sina/Ventoy`.
    let m0 = rt.state().disk_metric();
    assert!(m0.lines[0].text.contains("150.0G Used"));
    assert!(m0.tooltip.contains("Mounted Filesystems:"));
    assert!(m0.tooltip.contains("Removable / UDisks2:"));
    rt.enqueue(Msg::DiskBarPointerDown(PointerEvent {
        position: Point::new(1780.logical_px(), 12.logical_px()),
        local_position: Point::ZERO,
        button: Some(MouseButton::Middle),
        modifiers: Modifiers::empty(),
    }));
    rt.step().unwrap();
    assert_eq!(rt.state().disk_ui.selected_mount_idx, 1);
    let m1 = rt.state().disk_metric();
    assert!(m1.lines[0].text.contains("20.0G /Vento"));

    // Left-click on the Disk bar module opens the Disk popup surface.
    rt.enqueue(Msg::DiskBarPointerDown(PointerEvent {
        position: Point::new(1780.logical_px(), 12.logical_px()),
        local_position: Point::ZERO,
        button: Some(MouseButton::Left),
        modifiers: Modifiers::empty(),
    }));
    settle_ui_anims(&mut rt);
    assert!(rt.state().disk_ui.is_popup_visible());
    assert!(rt.rendered_buffer("bar-disk-popup").is_some());

    // Clicking the locked LUKS volume opens the inline passphrase input bar.
    rt.enqueue(Msg::DiskDevicePointerDown {
        path: String::from("/org/freedesktop/UDisks2/block_devices/sdc1"),
        ev: PointerEvent {
            position: Point::ZERO,
            local_position: Point::ZERO,
            button: Some(MouseButton::Left),
            modifiers: Modifiers::empty(),
        },
    });
    rt.step().unwrap();
    assert_eq!(
        rt.state().disk_ui.unlock_target.as_deref(),
        Some("/org/freedesktop/UDisks2/block_devices/sdc1")
    );

    // Simulating a failed UDisks2 mount action clears pending_ops and surfaces a clean error banner.
    rt.enqueue(Msg::DbusActionOutcome(DbusActionResult {
        lane: DbusActionLane::Desktop,
        bus: DbusBus::System,
        operation: String::from("Filesystem.Mount"),
        target: String::from("/org/freedesktop/UDisks2/block_devices/sdb1"),
        reply: waywi::dbus::DbusActionReply::Unit,
        error: Some(String::from(
            "Filesystem.Mount failed: org.freedesktop.UDisks2.Error.NotAuthorizedDismissed: Polkit authentication dismissed",
        )),
    }));
    rt.step().unwrap();
    assert_eq!(
        rt.state().disk_ui.last_error.as_deref(),
        Some("Polkit authentication dismissed")
    );
}

#[test]
fn quick_menu_settings_drawer_controls_persist_toml_and_apply_live() {
    use crate::app::config::{
        DesktopPoseMode, MetricPlacement, RightMetricId, SettingStepperId, SettingToggleId,
        SettingsDropdown, SettingsSection, WallpaperFit, WidgetConfig,
    };
    use crate::app::state::SoundCue;

    let mut rt = synthetic_rt();

    // Open Quick Menu and let slide animation settle.
    rt.enqueue(Msg::ClockMenuClick);
    settle_ui_anims(&mut rt);
    assert!(rt.state().quick_menu.is_popup_open());
    assert!(!rt.state().quick_menu.settings_open);

    // Open Power first, then toggle Settings: must be mutually exclusive.
    rt.enqueue(Msg::QuickMenuTogglePower);
    rt.step().unwrap();
    assert!(rt.state().quick_menu.power_menu_open);

    rt.enqueue(Msg::QuickMenuToggleSettings);
    rt.step().unwrap();
    assert!(rt.state().quick_menu.settings_open);
    assert!(!rt.state().quick_menu.power_menu_open);
    assert!(rt.rendered_buffer("bar-quick-menu").is_some());

    // General section: toggle 24h clock, booster, step power countdown.
    rt.enqueue(Msg::SettingsToggle(SettingToggleId::Clock24h));
    rt.enqueue(Msg::SettingsToggle(SettingToggleId::ForegroundBooster));
    rt.enqueue(Msg::SettingsStep {
        id: SettingStepperId::PowerCountdownSecs,
        delta: 2,
    });
    rt.step().unwrap();
    assert!(!rt.state().config.general.clock_24h);
    assert!(!rt.state().config.general.foreground_booster);
    assert_eq!(rt.state().config.general.power_countdown_secs, 5);

    // Audio section: disable UI feedback sounds while keeping XDG sounds on, then disable master XDG sounds.
    rt.enqueue(Msg::SettingsSelectSection(SettingsSection::Audio));
    rt.step().unwrap();
    assert_eq!(
        rt.state().settings_ui.active_section,
        SettingsSection::Audio
    );
    rt.enqueue(Msg::SettingsToggle(SettingToggleId::UiFeedbackSounds));
    rt.enqueue(Msg::SettingsStep {
        id: SettingStepperId::SoundVolumePct,
        delta: -2,
    });
    rt.step().unwrap();
    assert!(!rt.state().sounds.ui_feedback_enabled);
    assert_eq!(rt.state().config.audio.sound_volume_pct, 80);

    // UI cues are silenced while Bell (preview) still plays even with DND off!
    let prev_played = rt.state().sounds.played_cues.len();
    rt.enqueue(Msg::SettingsPreviewSound);
    rt.step().unwrap();
    assert_eq!(rt.state().sounds.played_cues.len(), prev_played + 1);
    assert_eq!(
        rt.state().sounds.played_cues.last().copied(),
        Some(SoundCue::Bell)
    );

    // Turning off master XDG Sound Theme silences Bell even when DND is off.
    rt.enqueue(Msg::SettingsToggle(SettingToggleId::XdgSoundsEnabled));
    rt.step().unwrap();
    assert!(!rt.state().notifications.dnd);
    let count_before_muted_preview = rt.state().sounds.played_cues.len();
    rt.enqueue(Msg::SettingsPreviewSound);
    rt.step().unwrap();
    assert_eq!(
        rt.state().sounds.played_cues.len(),
        count_before_muted_preview
    );

    // General section: open Renderer dropdown, select Auto (GPU), verify persistence & render.
    rt.enqueue(Msg::SettingsSelectSection(SettingsSection::General));
    rt.enqueue(Msg::SettingsToggleDropdown(SettingsDropdown::Renderer));
    rt.step().unwrap();
    assert_eq!(
        rt.state().settings_ui.open_dropdown,
        Some(SettingsDropdown::Renderer)
    );
    assert!(rt.rendered_buffer("bar-quick-menu").is_some());

    rt.enqueue(Msg::SettingsSelectDropdown {
        dropdown: SettingsDropdown::Renderer,
        index: 1,
    });
    rt.step().unwrap();
    assert_eq!(
        rt.state().config.general.renderer,
        crate::app::config::RendererMode::Auto
    );
    assert_eq!(rt.state().settings_ui.open_dropdown, None);

    // Select Low Memory profile via dropdown and verify persistence & render.
    rt.enqueue(Msg::SettingsToggleDropdown(SettingsDropdown::MemoryProfile));
    rt.step().unwrap();
    assert_eq!(
        rt.state().settings_ui.open_dropdown,
        Some(SettingsDropdown::MemoryProfile)
    );
    assert!(rt.rendered_buffer("bar-quick-menu").is_some());

    rt.enqueue(Msg::SettingsSelectDropdown {
        dropdown: SettingsDropdown::MemoryProfile,
        index: 1,
    });
    rt.step().unwrap();
    assert_eq!(
        rt.state().config.general.memory_profile,
        crate::app::config::MemoryProfile::LowMemory
    );
    assert_eq!(rt.state().settings_ui.open_dropdown, None);

    // Idle trim_memory() sweep keeps audio playback and UI rendering intact.
    rt.enqueue(Msg::UserIdle(IdleEvent::Idled(Duration::from_secs(120))));
    rt.enqueue(Msg::UserIdle(IdleEvent::Resumed(Duration::from_secs(120))));
    rt.step().unwrap();
    assert!(rt.rendered_buffer("bar-quick-menu").is_some());

    // Desktop section (Wallpaper + Companion Yuki subsections): open dropdown, select Contain,
    // test invalid path error + valid PNG dynamic load.
    rt.enqueue(Msg::SettingsSelectSection(SettingsSection::Desktop));
    rt.enqueue(Msg::SettingsToggleDropdown(SettingsDropdown::WallpaperFit));
    rt.step().unwrap();
    assert_eq!(
        rt.state().settings_ui.open_dropdown,
        Some(SettingsDropdown::WallpaperFit)
    );
    assert!(rt.rendered_buffer("bar-quick-menu").is_some());

    rt.enqueue(Msg::SettingsSelectDropdown {
        dropdown: SettingsDropdown::WallpaperFit,
        index: 1,
    });
    rt.step().unwrap();
    assert_eq!(rt.state().config.wallpaper.fit, WallpaperFit::Contain);
    assert_eq!(rt.state().settings_ui.open_dropdown, None);

    // Focus wallpaper path, type a nonexistent file via KeyEvent, press Enter -> error banner.
    rt.enqueue(Msg::SettingsWallpaperPathFocus);
    rt.step().unwrap();
    assert!(rt.state().settings_ui.wallpaper_focused);
    for ch in "/nonexistent/wp.png".chars() {
        rt.enqueue(Msg::SettingsKey(KeyEvent {
            key: Key::from_keysym(ch as u32),
            modifiers: Modifiers::empty(),
            repeat: false,
            utf8: Some(ch.to_string().into()),
        }));
    }
    rt.enqueue(Msg::SettingsKey(KeyEvent {
        key: Key::Enter,
        modifiers: Modifiers::empty(),
        repeat: false,
        utf8: None,
    }));
    rt.step().unwrap();
    assert!(rt.state().settings_ui.wallpaper_error.is_some());

    // Apply a real PNG on disk and verify dynamic load succeeds.
    let real_png = format!(
        "{}/assets/sprites/yuki_nagato_yakusoku_psp_portraits/21_witch_profile_right/base_body.png",
        env!("CARGO_MANIFEST_DIR")
    );
    rt.enqueue(Msg::SettingsWallpaperPathClear);
    rt.enqueue(Msg::SettingsWallpaperPathFocus);
    for ch in real_png.chars() {
        rt.enqueue(Msg::SettingsKey(KeyEvent {
            key: Key::from_keysym(ch as u32),
            modifiers: Modifiers::empty(),
            repeat: false,
            utf8: Some(ch.to_string().into()),
        }));
    }
    rt.enqueue(Msg::SettingsWallpaperPathApply);
    rt.step().unwrap();
    assert!(
        rt.state().settings_ui.wallpaper_error.is_none(),
        "unexpected wallpaper error: {:?}",
        rt.state().settings_ui.wallpaper_error
    );
    assert_eq!(rt.state().config.wallpaper.path, real_png);
    assert!(rt.state().wallpaper_asset.is_some());

    // Companion Yuki subsection inside Desktop: pin desktop pose, change Quick Menu pose, step scale & interval.
    rt.enqueue(Msg::TestLoadDesktopSprite);
    rt.enqueue(Msg::SettingsSelectDropdown {
        dropdown: SettingsDropdown::DesktopPose,
        index: 2,
    });
    rt.enqueue(Msg::SettingsSelectDropdown {
        dropdown: SettingsDropdown::QuickMenuPose,
        index: 2,
    });
    rt.enqueue(Msg::SettingsStep {
        id: SettingStepperId::DesktopScalePct,
        delta: -2,
    });
    rt.enqueue(Msg::SettingsStep {
        id: SettingStepperId::SpriteRotateIntervalSecs,
        delta: 1,
    });
    rt.step().unwrap();
    assert_eq!(
        rt.state().config.sprite.desktop_pose,
        DesktopPoseMode::Pinned(1)
    );
    assert_eq!(rt.state().desktop_sprite.active_idx, 1);
    assert_eq!(rt.state().quick_menu.sprite_pose_idx, 2);
    assert_eq!(rt.state().config.sprite.desktop_scale_pct, 90);
    assert_eq!(rt.state().config.sprite.rotate_interval_secs, 210);

    // Bar section: toggle System Info (logo keeps CRUST ArrowR cap), MPRIS, reorder metrics & swap Bar <-> Drawer!
    rt.enqueue(Msg::SettingsSelectSection(SettingsSection::Bar));
    rt.enqueue(Msg::SettingsToggle(SettingToggleId::WidgetSysInfo));
    rt.enqueue(Msg::SettingsToggle(SettingToggleId::WidgetMpris));
    // Move CPU into Drawer (Bar -> Drawer) and Bluetooth onto Bar (Drawer -> Hidden -> Bar), and reorder CPU before Audio!
    rt.enqueue(Msg::SettingsCycleMetricPlacement(RightMetricId::Cpu));
    rt.enqueue(Msg::SettingsCycleMetricPlacement(RightMetricId::Bluetooth));
    rt.enqueue(Msg::SettingsCycleMetricPlacement(RightMetricId::Bluetooth));
    rt.enqueue(Msg::SettingsMoveMetric {
        id: RightMetricId::Cpu,
        delta: -1,
    });
    rt.enqueue(Msg::SettingsListScroll(ScrollEvent {
        position: Point::ZERO,
        local_position: Point::ZERO,
        delta_x: 0.logical_px(),
        delta_y: 120.logical_px(),
        discrete_x: 0,
        discrete_y: 2,
        modifiers: Modifiers::empty(),
        ..ScrollEvent::default()
    }));
    rt.step().unwrap();
    assert!(!rt.state().config.widgets.show_sysinfo);
    assert!(!rt.state().config.widgets.show_mpris);
    assert_eq!(
        rt.state().config.widgets.placement_of(RightMetricId::Cpu),
        MetricPlacement::Drawer
    );
    assert_eq!(
        rt.state()
            .config
            .widgets
            .placement_of(RightMetricId::Bluetooth),
        MetricPlacement::Bar
    );
    assert_eq!(rt.state().config.widgets.right_metrics[0].id, RightMetricId::Cpu);
    // Hovering CPU now opens/keeps drawer open, while hovering Bluetooth (now on Bar) does NOT!
    assert!(rt.state().is_drawer_target(HoverTarget::Cpu));
    assert!(!rt.state().is_drawer_target(HoverTarget::Bluetooth));
    assert!(rt.state().settings_ui.list_scroll_y > 0.0);
    assert!(rt.rendered_buffer("bar").is_some());

    // Verify config.toml persisted to disk and reloads identically!
    let saved_path = rt.state().config_path.clone();
    assert!(saved_path.is_file());
    let reloaded = WidgetConfig::load_from_path(&saved_path);
    assert_eq!(reloaded, rt.state().config);

    // Reset Defaults restores everything cleanly.
    rt.enqueue(Msg::SettingsResetDefaults);
    rt.step().unwrap();
    assert_eq!(rt.state().config, WidgetConfig::default());
    assert!(rt.state().sounds.event_sounds_enabled);
    assert!(rt.state().config.widgets.show_sysinfo);
    assert!(rt.state().config.wallpaper.path.is_empty());
    assert!(!rt.state().is_drawer_target(HoverTarget::Cpu));
    assert!(rt.state().is_drawer_target(HoverTarget::Bluetooth));

    let _ = std::fs::remove_file(&saved_path);
}

#[test]
fn mixer_popup_routing_card_switches_devices_ports_profiles_and_balance() {
    use waywi::audio::{
        AudioCard, AudioChannelPosition, AudioPort, AudioPortAvailability, AudioProfile,
    };

    let mut rt = synthetic_rt();
    let analog_sink = AudioDevice {
        id: 57,
        name: String::from("alsa_output.pci-0000_0c_00.6.analog-stereo"),
        description: String::from("ALC1220 Analog"),
        is_default: true,
        volume: AudioVolume {
            linear: 0.60,
            channels: vec![0.60, 0.60],
            channel_map: vec![
                AudioChannelPosition::FrontLeft,
                AudioChannelPosition::FrontRight,
            ],
            ..AudioVolume::default()
        },
        active_port: Some(String::from("analog-output-headphones")),
        ports: vec![
            AudioPort {
                name: String::from("analog-output-headphones"),
                description: String::from("Headphones"),
                availability: AudioPortAvailability::Available,
                priority: 9900,
                ..AudioPort::default()
            },
            AudioPort {
                name: String::from("analog-output-lineout"),
                description: String::from("Line Out"),
                availability: AudioPortAvailability::Unavailable,
                priority: 9000,
                ..AudioPort::default()
            },
        ],
    };
    let hdmi_sink = AudioDevice {
        id: 55,
        name: String::from("alsa_output.pci-0000_01_00.1.hdmi-stereo"),
        description: String::from("HDMI Monitor"),
        active_port: Some(String::from("hdmi-output-0")),
        ports: vec![AudioPort {
            name: String::from("hdmi-output-0"),
            description: String::from("HDMI / DisplayPort"),
            availability: AudioPortAvailability::Available,
            priority: 5900,
            ..AudioPort::default()
        }],
        ..AudioDevice::default()
    };
    let mic_source = AudioDevice {
        id: 61,
        name: String::from("alsa_input.pci-0000_0c_00.6.analog-stereo"),
        description: String::from("Built-in Mic"),
        is_default: true,
        volume: AudioVolume {
            linear: 0.80,
            channels: vec![0.80, 0.80],
            channel_map: vec![
                AudioChannelPosition::FrontLeft,
                AudioChannelPosition::FrontRight,
            ],
            ..AudioVolume::default()
        },
        active_port: Some(String::from("analog-input-front-mic")),
        ports: vec![
            AudioPort {
                name: String::from("analog-input-front-mic"),
                description: String::from("Front Microphone"),
                availability: AudioPortAvailability::Available,
                priority: 8500,
                ..AudioPort::default()
            },
            AudioPort {
                name: String::from("analog-input-rear-mic"),
                description: String::from("Rear Microphone"),
                availability: AudioPortAvailability::Unknown,
                priority: 8200,
                ..AudioPort::default()
            },
        ],
    };

    rt.enqueue(Msg::AudioUpdated(Arc::new(AudioSnapshot {
        default_sink_id: Some(57),
        sinks: vec![analog_sink.clone(), hdmi_sink],
        default_source_id: Some(61),
        sources: vec![mic_source],
        cards: vec![AudioCard {
            id: 45,
            name: String::from("alsa_card.pci-0000_0c_00.6"),
            description: String::from("Starship/Matisse HD Audio Controller"),
            active_profile: Some(String::from("output:analog-stereo+input:analog-stereo")),
            profiles: vec![
                AudioProfile {
                    index: 1,
                    name: String::from("output:analog-stereo+input:analog-stereo"),
                    description: String::from("Analog Stereo Duplex"),
                    available: true,
                    priority: 6565,
                },
                AudioProfile {
                    index: 2,
                    name: String::from("pro-audio"),
                    description: String::from("Pro Audio"),
                    available: true,
                    priority: 1,
                },
                AudioProfile {
                    index: 3,
                    name: String::from("output:iec958-stereo"),
                    description: String::from("Digital Stereo (IEC958)"),
                    available: false,
                    priority: 5500,
                },
            ],
        }],
        ..AudioSnapshot::default()
    })));
    rt.step().unwrap();

    // Tooltip shows active port `(Headphones)` and omits Balance when centered.
    let tip = rt.state().wireplumber_metric().tooltip;
    assert!(tip.contains("(Headphones)"), "got tooltip: {tip}");
    assert!(!tip.contains("Balance:"), "got tooltip: {tip}");

    // Open Mixer Popup and expand the Routing & Balance card.
    rt.enqueue(Msg::MixerBarPointerDown(PointerEvent {
        position: Point::new(1650.logical_px(), 12.logical_px()),
        local_position: Point::ZERO,
        button: Some(MouseButton::Left),
        modifiers: Modifiers::empty(),
    }));
    rt.enqueue(Msg::MixerToggleRouting);
    settle_ui_anims(&mut rt);
    assert!(rt.state().audio_ui.routing_open);
    assert!(rt.rendered_buffer("bar-mixer-popup").is_some());

    // Switch port to Line Out and verify optimistic state + tooltip update.
    rt.enqueue(Msg::MixerSelectPort(String::from("analog-output-lineout")));
    rt.step().unwrap();
    assert_eq!(
        rt.state()
            .audio
            .as_ref()
            .unwrap()
            .default_sink()
            .unwrap()
            .active_port
            .as_deref(),
        Some("analog-output-lineout")
    );
    assert!(
        rt.state()
            .wireplumber_metric()
            .tooltip
            .contains("(Line Out)")
    );

    // Toggle Card Profile dropdown, render, then select `pro-audio`.
    rt.enqueue(Msg::MixerToggleProfiles);
    rt.step().unwrap();
    assert!(rt.state().audio_ui.profiles_open);
    assert!(rt.rendered_buffer("bar-mixer-popup").is_some());

    // Scroll inside the expanded routing list (profile dropdown pushes content over viewport).
    rt.enqueue(Msg::MixerRoutingScroll(ScrollEvent {
        position: Point::ZERO,
        local_position: Point::ZERO,
        delta_x: 0.logical_px(),
        delta_y: 120.logical_px(),
        discrete_x: 0,
        discrete_y: 2,
        modifiers: Modifiers::empty(),
        ..ScrollEvent::default()
    }));
    rt.step().unwrap();
    assert!(rt.state().audio_ui.routing_scroll_y > 0.0);

    rt.enqueue(Msg::MixerSelectProfile {
        card_id: 45,
        profile_name: String::from("pro-audio"),
    });
    rt.step().unwrap();
    assert!(!rt.state().audio_ui.profiles_open);
    assert_eq!(
        rt.state().audio.as_ref().unwrap().cards[0]
            .active_profile
            .as_deref(),
        Some("pro-audio")
    );

    // Balance seek to 25% of track (balance = -0.50 -> Left 50%), then scroll right, then reset.
    let bal_w = crate::widgets::mixer_popup::routing::BALANCE_TRACK_W;
    rt.enqueue(Msg::MixerBalanceSeekClick(PointerEvent {
        position: Point::ZERO,
        local_position: Point::new((bal_w * 0.25).logical_px(), 9.logical_px()),
        button: Some(MouseButton::Left),
        modifiers: Modifiers::empty(),
    }));
    rt.step().unwrap();
    let bal_left = rt.state().audio.as_ref().unwrap().target_balance(false);
    assert!(
        (bal_left - (-0.50)).abs() < 1e-2,
        "expected -0.50 balance, got {bal_left}"
    );
    let bal_tip = rt.state().wireplumber_metric().tooltip;
    assert!(bal_tip.contains("Balance: L 50%"), "got tooltip: {bal_tip}");
    assert!(rt.rendered_buffer("bar-mixer-popup").is_some());

    rt.enqueue(Msg::MixerBalanceScroll(ScrollEvent {
        position: Point::ZERO,
        local_position: Point::ZERO,
        delta_x: 0.logical_px(),
        delta_y: (-1.0).logical_px(),
        discrete_x: 0,
        discrete_y: -1,
        modifiers: Modifiers::empty(),
        ..ScrollEvent::default()
    }));
    rt.step().unwrap();
    let bal_nudged = rt.state().audio.as_ref().unwrap().target_balance(false);
    assert!(
        (bal_nudged - (-0.45)).abs() < 1e-2,
        "expected -0.45 balance after scroll up, got {bal_nudged}"
    );

    // Right-click resets balance back to dead center (0.0).
    rt.enqueue(Msg::MixerBalanceSeekClick(PointerEvent {
        position: Point::ZERO,
        local_position: Point::ZERO,
        button: Some(MouseButton::Right),
        modifiers: Modifiers::empty(),
    }));
    rt.step().unwrap();
    assert!(rt
        .state()
        .audio
        .as_ref()
        .unwrap()
        .target_balance(false)
        .abs()
        < 1e-3);

    // Switch default output device to HDMI Monitor (id 55).
    rt.enqueue(Msg::MixerSelectDevice(55));
    rt.step().unwrap();
    assert_eq!(
        rt.state()
            .audio
            .as_ref()
            .unwrap()
            .default_sink()
            .unwrap()
            .id,
        55
    );

    // Switch target to Input (Source) and render cleanly.
    rt.enqueue(Msg::MixerSetTarget(AudioControlTarget::Source));
    rt.step().unwrap();
    assert_eq!(rt.state().audio_target, AudioControlTarget::Source);
    assert_eq!(rt.state().audio_ui.routing_scroll_y, 0.0);
    assert!(rt.rendered_buffer("bar-mixer-popup").is_some());

    // Closing mixer popup resets routing panel state cleanly.
    rt.enqueue(Msg::CloseMixerPopup);
    rt.step().unwrap();
    assert!(!rt.state().audio_ui.routing_open);
    assert!(!rt.state().audio_ui.profiles_open);
    assert_eq!(rt.state().audio_ui.routing_scroll_y, 0.0);
}

#[test]
fn mixer_per_app_stream_routing_expands_picker_and_moves_stream() {
    use waywi::audio::AudioStream;

    let mut rt = synthetic_rt();
    let snap = AudioSnapshot {
        default_sink_id: Some(1),
        sinks: vec![
            AudioDevice {
                id: 1,
                name: String::from("alsa_output.pci-0000_0c_00.6.analog-stereo"),
                description: String::from("Headphones"),
                is_default: true,
                volume: AudioVolume {
                    linear: 0.65,
                    ..AudioVolume::default()
                },
                ..AudioDevice::default()
            },
            AudioDevice {
                id: 2,
                name: String::from("alsa_output.pci-0000_01_00.1.hdmi-stereo"),
                description: String::from("HDMI Speakers"),
                volume: AudioVolume {
                    linear: 0.80,
                    ..AudioVolume::default()
                },
                ..AudioDevice::default()
            },
        ],
        default_source_id: Some(11),
        sources: vec![
            AudioDevice {
                id: 11,
                name: String::from("alsa_input.front-mic"),
                description: String::from("Front Mic"),
                is_default: true,
                volume: AudioVolume {
                    linear: 0.75,
                    ..AudioVolume::default()
                },
                ..AudioDevice::default()
            },
            AudioDevice {
                id: 12,
                name: String::from("alsa_input.usb-mic"),
                description: String::from("USB Condenser"),
                volume: AudioVolume {
                    linear: 0.90,
                    ..AudioVolume::default()
                },
                ..AudioDevice::default()
            },
        ],
        streams: vec![
            AudioStream {
                id: 10,
                direction: AudioDirection::Output,
                name: String::from("Firefox"),
                device_id: Some(1),
                volume: AudioVolume {
                    linear: 0.70,
                    ..AudioVolume::default()
                },
                ..AudioStream::default()
            },
            AudioStream {
                id: 20,
                direction: AudioDirection::Input,
                name: String::from("OBS Studio"),
                device_id: Some(11),
                volume: AudioVolume {
                    linear: 0.85,
                    ..AudioVolume::default()
                },
                ..AudioStream::default()
            },
        ],
        ..AudioSnapshot::default()
    };

    rt.enqueue(Msg::AudioUpdated(Arc::new(snap)));
    rt.enqueue(Msg::MixerBarPointerDown(PointerEvent {
        position: Point::new(1650.logical_px(), 12.logical_px()),
        local_position: Point::ZERO,
        button: Some(MouseButton::Left),
        modifiers: Modifiers::empty(),
    }));
    settle_ui_anims(&mut rt);
    assert!(rt.state().audio_ui.is_popup_open());
    assert_eq!(rt.state().audio_ui.expanded_stream_route, None);

    // Expand inline output picker for Firefox (stream 10) and render headless.
    rt.enqueue(Msg::MixerToggleStreamRoute {
        direction: AudioDirection::Output,
        stream_id: 10,
    });
    rt.step().unwrap();
    assert_eq!(
        rt.state().audio_ui.expanded_stream_route,
        Some((AudioDirection::Output, 10))
    );
    let buf = rt
        .rendered_buffer("bar-mixer-popup")
        .expect("mixer popup renders headless with route picker open");
    let sz = rt.surface_logical_size("bar-mixer-popup").unwrap();
    let width = sz.width.get().round() as usize;
    let popup_left = rt
        .state()
        .audio_ui
        .popup_left_x
        .clamp(8.0, (rt.state().bar_width - crate::theme::MIXER_POPUP_WIDTH - 8.0).max(8.0))
        .round() as usize;
    let popup_right = popup_left + crate::theme::MIXER_POPUP_WIDTH.round() as usize;
    let overflow_px = buf.as_chunks::<4>().0.iter().enumerate().any(|(i, px)| {
        let x = i % width;
        x > popup_right + 1 && px[3] > 0
    });
    assert!(
        !overflow_px,
        "per-app volume readout must not overflow past the right edge of the mixer popup"
    );

    // Move Firefox to HDMI Speakers (sink 2): updates device_id optimistically & collapses picker.
    rt.enqueue(Msg::MixerMoveStream {
        direction: AudioDirection::Output,
        stream_id: 10,
        device_id: 2,
    });
    rt.step().unwrap();
    assert_eq!(rt.state().audio_ui.expanded_stream_route, None);
    let moved_dev = rt
        .state()
        .audio
        .as_ref()
        .and_then(|a| a.playback_streams().find(|s| s.id == 10))
        .and_then(|s| s.device_id);
    assert_eq!(moved_dev, Some(2));
    assert!(rt.rendered_buffer("bar-mixer-popup").is_some());

    // Switch to Input target, expand capture stream 20, and move it to USB Condenser (source 12).
    rt.enqueue(Msg::MixerSetTarget(AudioControlTarget::Source));
    rt.enqueue(Msg::MixerToggleStreamRoute {
        direction: AudioDirection::Input,
        stream_id: 20,
    });
    rt.step().unwrap();
    assert_eq!(
        rt.state().audio_ui.expanded_stream_route,
        Some((AudioDirection::Input, 20))
    );
    assert!(rt.rendered_buffer("bar-mixer-popup").is_some());

    rt.enqueue(Msg::MixerMoveStream {
        direction: AudioDirection::Input,
        stream_id: 20,
        device_id: 12,
    });
    rt.step().unwrap();
    let moved_src = rt
        .state()
        .audio
        .as_ref()
        .and_then(|a| a.capture_streams().find(|s| s.id == 20))
        .and_then(|s| s.device_id);
    assert_eq!(moved_src, Some(12));

    // Re-expand stream 20, then send a snapshot without it -> stale expansion clears automatically.
    rt.enqueue(Msg::MixerToggleStreamRoute {
        direction: AudioDirection::Input,
        stream_id: 20,
    });
    rt.step().unwrap();
    assert!(rt.state().audio_ui.expanded_stream_route.is_some());
    rt.enqueue(Msg::AudioUpdated(Arc::new(AudioSnapshot::default())));
    rt.step().unwrap();
    assert_eq!(rt.state().audio_ui.expanded_stream_route, None);
}

#[test]
fn config_toml_hot_reload_applies_live_and_ignores_unchanged_or_deleted() {
    use crate::app::config::{MetricPlacement, RightMetricId, WidgetConfig};
    use crate::app::visualizer::VisualizerMode;

    let mut rt = synthetic_rt();
    let cfg_path = rt.state().config_path.clone();

    // Open mixer popup first so we can verify hiding `audio` via hot-reload closes it automatically.
    rt.enqueue(Msg::MixerBarPointerDown(PointerEvent {
        position: Point::new(1650.logical_px(), 12.logical_px()),
        local_position: Point::ZERO,
        button: Some(MouseButton::Left),
        modifiers: Modifiers::empty(),
    }));
    rt.step().unwrap();
    assert!(rt.state().audio_ui.is_popup_open());

    // Prepare externally edited config on disk.
    let mut external = WidgetConfig::default();
    external.general.clock_24h = false;
    external.general.clock_alt_default = true;
    external.audio.sound_volume_pct = 70;
    external.sprite.quick_menu_pose = 2;
    external.widgets.show_visualizer = false;
    external.widgets.visualizer_mode = VisualizerMode::Oscilloscope;
    external
        .widgets
        .set_metric_placement(RightMetricId::Audio, MetricPlacement::Hidden);
    external.save_to_path(&cfg_path).unwrap();

    // Deleted event must be safely ignored without touching live state.
    rt.enqueue(Msg::ConfigFileChanged(FileWatchEvent {
        path: cfg_path.clone(),
        kind: FileWatchKind::Deleted,
    }));
    rt.step().unwrap();
    assert!(rt.state().config.general.clock_24h);
    assert!(rt.state().audio_ui.is_popup_open());

    // Modified event hot-reloads every changed live setting without restarting.
    rt.enqueue(Msg::ConfigFileChanged(FileWatchEvent {
        path: cfg_path.clone(),
        kind: FileWatchKind::Modified,
    }));
    rt.step().unwrap();
    assert!(!rt.state().config.general.clock_24h);
    assert!(rt.state().clock_alt);
    assert!((rt.state().sounds.volume_scale - 0.70).abs() < 1e-4);
    assert_eq!(rt.state().quick_menu.sprite_pose_idx, 2);
    assert!(!rt.state().config.widgets.show_visualizer);
    assert_eq!(rt.state().visualizer.mode, VisualizerMode::Oscilloscope);
    assert!(!rt.state().audio_ui.is_popup_open());

    // Duplicate event with identical file content is a clean no-op.
    let seq_before = rt.state().visualizer.frame_seq;
    rt.enqueue(Msg::ConfigFileChanged(FileWatchEvent {
        path: cfg_path.clone(),
        kind: FileWatchKind::Modified,
    }));
    rt.step().unwrap();
    assert_eq!(rt.state().visualizer.frame_seq, seq_before);

    // Transient empty file (mid-truncate) must not reset config to defaults.
    std::fs::write(&cfg_path, "").unwrap();
    rt.enqueue(Msg::ConfigFileChanged(FileWatchEvent {
        path: cfg_path.clone(),
        kind: FileWatchKind::Modified,
    }));
    rt.step().unwrap();
    assert!(!rt.state().config.general.clock_24h);
    assert_eq!(rt.state().visualizer.mode, VisualizerMode::Oscilloscope);

    let _ = std::fs::remove_file(&cfg_path);
}

#[test]
fn notification_mode_cycles_off_no_sound_and_dnd() {
    use crate::app::notifications::{NotificationMode, NotificationSoundPlan};
    let mut rt = synthetic_rt();
    assert_eq!(rt.state().notifications.mode, NotificationMode::Normal);
    assert!(!rt.state().notifications.mutes_sounds());
    assert!(!rt.state().notifications.suppresses_popups());

    // Normal -> Silent (No Sound Only): popups still appear, sound muted.
    rt.enqueue(Msg::NotifCycleMode);
    rt.step().unwrap();
    assert_eq!(rt.state().notifications.mode, NotificationMode::Silent);
    assert!(rt.state().notifications.mutes_sounds());
    assert!(!rt.state().notifications.suppresses_popups());
    assert!(!rt.state().notifications.dnd);

    rt.enqueue(Msg::NotificationEvent(Box::new(
        NotificationEvent::Received(Box::new(DesktopNotification {
            id: 701,
            app_name: String::from("Mail"),
            summary: String::from("Silent popup test"),
            body: String::from("Popup should still show"),
            ..DesktopNotification::default()
        })),
    )));
    rt.step().unwrap();
    assert!(
        rt.state().notifications.active_ticker.is_some(),
        "No Sound Only mode must keep incoming popup ticker visible"
    );
    assert_eq!(
        rt.state().notifications.last_sound_plan,
        NotificationSoundPlan::Silent
    );

    // Silent -> DND: both popups and sounds suppressed.
    rt.enqueue(Msg::NotifCycleMode);
    rt.step().unwrap();
    assert_eq!(rt.state().notifications.mode, NotificationMode::Dnd);
    assert!(rt.state().notifications.mutes_sounds());
    assert!(rt.state().notifications.suppresses_popups());
    assert!(rt.state().notifications.dnd);
    assert!(rt.state().notifications.active_ticker.is_none());

    // DND -> Normal
    rt.enqueue(Msg::NotifCycleMode);
    rt.step().unwrap();
    assert_eq!(rt.state().notifications.mode, NotificationMode::Normal);
    assert!(!rt.state().notifications.dnd);
}

#[test]
fn quick_settings_panel_horizontal_scroll_and_brightness_drag() {
    use waywi::system::{BacklightDevice, BrightnessSnapshot};
    let mut rt = synthetic_rt();

    rt.enqueue(Msg::ClockMenuClick);
    settle_ui_anims(&mut rt);
    rt.enqueue(Msg::QuickMenuToggleQs);
    rt.step().unwrap();
    assert!(rt.state().quick_menu.quick_settings_open);

    // Populate a synthetic backlight device and render QS panel cleanly.
    rt.enqueue(Msg::BrightnessSampled(BrightnessSnapshot {
        backlights: vec![BacklightDevice {
            name: String::from("intel_backlight"),
            path: std::path::PathBuf::from("/sys/class/backlight/intel_backlight"),
            brightness: 500,
            actual_brightness: 500,
            max_brightness: 1000,
            device_type: Some(String::from("raw")),
        }],
        external_monitors: Vec::new(),
    }));
    rt.step().unwrap();
    let buf = rt
        .rendered_buffer("bar-quick-menu")
        .expect("bar-quick-menu renders Quick Settings panel");
    assert!(buf.as_chunks::<4>().0.iter().any(|px| px[3] > 0));

    // Horizontal scrolling shifts qs_scroll_x forward and back.
    rt.enqueue(Msg::QsPageStep(1));
    rt.step().unwrap();
    assert!(rt.state().quick_menu.qs_scroll_x > 0.0);
    rt.enqueue(Msg::QsPageStep(-1));
    rt.step().unwrap();
    assert!(rt.state().quick_menu.qs_scroll_x.abs() < 1e-3);

    // Draggable brightness bar updates optimistic backlight level when dragging INSIDE the popup box.
    let track_w = crate::widgets::quick_menu::quick_settings::QS_BRIGHTNESS_TRACK_W;
    let track_left_x = 1560.0;
    let press_ev = PointerEvent {
        position: Point::new((track_left_x + track_w * 0.25).logical_px(), 360.logical_px()),
        local_position: Point::new((track_w * 0.25).logical_px(), 12.logical_px()),
        button: Some(MouseButton::Left),
        modifiers: Modifiers::empty(),
    };
    rt.enqueue(Msg::QsBrightnessPointerDown(press_ev));
    rt.step().unwrap();
    assert!(rt.state().active_drag.is_some());
    assert!((rt.state().brightness.as_ref().unwrap().backlights[0].percent() - 25.0).abs() < 1.0);

    // Move cursor directly INSIDE the Quick Menu popup bounds — top-most drag-capture layer must receive it!
    assert!(rt.pointer_move_surface_point(
        "bar-quick-menu",
        track_left_x + track_w * 0.80,
        360.0,
    ));
    rt.step().unwrap();
    assert!((rt.state().brightness.as_ref().unwrap().backlights[0].percent() - 80.0).abs() < 1.0);

    rt.enqueue(Msg::SliderDragEnd(PointerEvent {
        position: Point::new((track_left_x + track_w * 0.80).logical_px(), 360.logical_px()),
        local_position: Point::new((track_w * 0.80).logical_px(), 12.logical_px()),
        button: Some(MouseButton::Left),
        modifiers: Modifiers::empty(),
    }));
    rt.step().unwrap();
    assert!(rt.state().active_drag.is_none());
}

#[test]
fn draggable_mixer_volume_and_mpris_seek_sliders() {
    let mut rt = synthetic_rt();

    // Seed audio snapshot with default sink at 40%.
    let snap = AudioSnapshot {
        default_sink_id: Some(1),
        sinks: vec![AudioDevice {
            id: 1,
            name: String::from("alsa_output.test"),
            description: String::from("Test Speakers"),
            is_default: true,
            volume: AudioVolume {
                linear: 0.4,
                db: Some(0.0),
                muted: false,
                channels: vec![0.4, 0.4],
                channel_map: vec![
                    AudioChannelPosition::FrontLeft,
                    AudioChannelPosition::FrontRight,
                ],
            },
            ports: Vec::new(),
            active_port: None,
        }],
        ..AudioSnapshot::default()
    };
    rt.enqueue(Msg::AudioUpdated(std::sync::Arc::new(snap)));
    rt.step().unwrap();

    // Press -> Drag -> Release on master track updates volume continuously and clears active_drag.
    let w = crate::theme::MIXER_TRACK_WIDTH;
    rt.enqueue(Msg::MixerMasterSeekClick(PointerEvent {
        position: Point::new((200.0 + w * 0.5).logical_px(), 100.logical_px()),
        local_position: Point::new((w * 0.5).logical_px(), 6.logical_px()),
        button: Some(MouseButton::Left),
        modifiers: Modifiers::empty(),
    }));
    rt.step().unwrap();
    assert!(rt.state().active_drag.is_some());
    assert!((rt.state().audio.as_ref().unwrap().sinks[0].volume.linear - 0.5).abs() < 0.02);

    rt.enqueue(Msg::SliderDragMove(PointerEvent {
        position: Point::new((200.0 + w * 0.85).logical_px(), 100.logical_px()),
        local_position: Point::new((w * 0.85).logical_px(), 6.logical_px()),
        button: None,
        modifiers: Modifiers::empty(),
    }));
    rt.step().unwrap();
    assert!((rt.state().audio.as_ref().unwrap().sinks[0].volume.linear - 0.85).abs() < 0.02);

    rt.enqueue(Msg::SliderDragEnd(PointerEvent {
        position: Point::new((200.0 + w * 0.90).logical_px(), 100.logical_px()),
        local_position: Point::new((w * 0.90).logical_px(), 6.logical_px()),
        button: Some(MouseButton::Left),
        modifiers: Modifiers::empty(),
    }));
    rt.step().unwrap();
    assert!(rt.state().active_drag.is_none());
    assert!((rt.state().audio.as_ref().unwrap().sinks[0].volume.linear - 0.90).abs() < 0.02);
}

#[test]
fn logind_boot_loader_entries_and_expanded_config_round_trip() {
    use crate::app::config::{SettingStepperId, SettingToggleId, WidgetConfig};
    use crate::app::quick_menu::PowerAction;
    let mut rt = synthetic_rt();

    // Feed logind snapshot with BootLoaderEntries + BootMenu/BootEntry capabilities.
    let mut caps = LogindPowerCapabilities::default();
    caps.power_off = PowerActionSupport::Yes;
    caps.reboot = PowerActionSupport::Yes;
    caps.reboot_to_boot_loader_menu = PowerActionSupport::Yes;
    caps.reboot_to_boot_loader_entry = PowerActionSupport::Yes;
    let mut snap = LogindSnapshot::default();
    snap.power_capabilities = caps;
    snap.boot_loader_entries = vec![
        String::from("gentoo-6.12.conf"),
        String::from("windows.conf"),
    ];
    rt.enqueue(Msg::LogindEvent(LogindEvent::Snapshot(Box::new(snap))));
    rt.enqueue(Msg::ClockMenuClick);
    settle_ui_anims(&mut rt);
    rt.enqueue(Msg::QuickMenuTogglePower);
    rt.step().unwrap();

    assert!(rt.state().quick_menu.has_boot_loader_entries());
    assert_eq!(
        rt.state().quick_menu.selected_boot_entry(),
        Some("gentoo-6.12.conf")
    );
    rt.enqueue(Msg::QuickMenuBootEntryCycle(1));
    rt.step().unwrap();
    assert_eq!(
        rt.state().quick_menu.selected_boot_entry(),
        Some("windows.conf")
    );
    rt.enqueue(Msg::QuickMenuBootEntryArm);
    rt.step().unwrap();
    assert_eq!(
        rt.state().quick_menu.logind.reboot_to_boot_loader_entry.as_deref(),
        Some("windows.conf")
    );
    rt.enqueue(Msg::QuickMenuPowerAction(PowerAction::RebootToEntry));
    rt.step().unwrap();
    assert_eq!(
        rt.state().quick_menu.pending_power.map(|p| p.action),
        Some(PowerAction::RebootToEntry)
    );
    rt.enqueue(Msg::QuickMenuBootEntryClear);
    rt.step().unwrap();
    assert!(rt.state().quick_menu.logind.reboot_to_boot_loader_entry.is_none());

    // Expanded Config toggles & steppers round-trip cleanly via TOML.
    rt.enqueue(Msg::SettingsToggle(SettingToggleId::WidgetClipboard));
    rt.enqueue(Msg::SettingsToggle(SettingToggleId::WidgetPrivacy));
    rt.enqueue(Msg::SettingsToggle(SettingToggleId::WidgetLogo));
    rt.enqueue(Msg::SettingsToggle(SettingToggleId::ClipboardMaskSecrets));
    rt.enqueue(Msg::SettingsStep {
        id: SettingStepperId::ClipboardMaxItems,
        delta: 2,
    });
    rt.enqueue(Msg::SettingsStep {
        id: SettingStepperId::ZoomDefaultPct,
        delta: 1,
    });
    rt.step().unwrap();
    assert!(!rt.state().config.widgets.show_clipboard);
    assert!(!rt.state().config.widgets.show_privacy);
    assert!(!rt.state().config.widgets.show_logo);
    assert!(!rt.state().clipboard.mask_secrets);
    assert_eq!(rt.state().clipboard.max_entries, 50);
    assert_eq!(rt.state().config.general.zoom_default_pct, 260);

    let toml = rt.state().config.to_toml();
    let parsed = WidgetConfig::from_toml(&toml);
    assert_eq!(parsed, rt.state().config);
}

#[test]
fn iwd_wifi_popup_stack_detection_passphrase_and_render() {
    use waywi::dbus::{
        DbusNameOwnerEvent, IwdAccessPointState, IwdAdapter, IwdAgentEvent, IwdAgentRequest,
        IwdDevice, IwdDeviceMode, IwdNetwork, IwdSecurity, IwdSnapshot, IwdStationState,
        PrimaryWifiBackend,
    };

    let mut rt = synthetic_rt();

    // Detect standalone iwd without NetworkManager.
    rt.enqueue(Msg::NetworkStackNameOwner(DbusNameOwnerEvent {
        name: String::from("net.connman.iwd"),
        old_owner: None,
        new_owner: Some(String::from(":1.42")),
    }));
    rt.enqueue(Msg::NetworkStackNameOwner(DbusNameOwnerEvent {
        name: String::from("org.freedesktop.NetworkManager"),
        old_owner: None,
        new_owner: None,
    }));
    rt.enqueue(Msg::IwdUpdated(IwdSnapshot {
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
    }));
    rt.step().unwrap();
    assert_eq!(rt.state().net_stack.primary_wifi(), PrimaryWifiBackend::Iwd);

    // Incoming iwd.Agent passphrase request opens the popup and mounts the prompt bar cleanly.
    rt.enqueue(Msg::IwdAgentEvent(Box::new(IwdAgentEvent::Request(
        IwdAgentRequest::Passphrase {
            request_id: 77,
            network_path: String::from("/net/connman/iwd/0/3/net_guest"),
        },
    ))));
    settle_ui_anims(&mut rt);
    assert!(rt.state().wifi_ui.is_popup_open());
    assert_eq!(
        rt.state().wifi_ui.pending_prompt.as_ref().map(|p| p.ssid.as_str()),
        Some("GuestNet")
    );
    let buf = rt
        .rendered_buffer("bar-wifi-popup")
        .expect("Wi-Fi popup renders");
    assert!(buf.as_chunks::<4>().0.iter().any(|px| px[3] > 0));

    // Cancelling the prompt clears it cleanly.
    rt.enqueue(Msg::WifiPromptCancel);
    rt.step().unwrap();
    assert!(rt.state().wifi_ui.pending_prompt.is_none());

    // Bar/exp Wi-Fi metric shows connected SSID (scrolling marquee for long SSID) + signal and defaults to Drawer.
    let metric = rt.state().wifi_metric();
    assert!(metric.joined_text().contains("SinaHom"));
    assert!(metric.joined_text().contains("60%"));
    assert_eq!(
        rt.state()
            .config
            .widgets
            .placement_of(crate::app::config::RightMetricId::Wifi),
        crate::app::config::MetricPlacement::Drawer
    );
    // Advancing marquee tick shifts long SSID smoothly.
    for _ in 0..8 {
        rt.enqueue(Msg::WifiMarqueeTick);
    }
    rt.step().unwrap();
    let scrolled_metric = rt.state().wifi_metric();
    assert_ne!(metric.joined_text(), scrolled_metric.joined_text());

    // Hotspot / SoftAP form validation + active AP card rendering + stop flow.
    rt.enqueue(Msg::WifiToggleApConfig);
    rt.step().unwrap();
    assert!(rt.state().wifi_ui.ap_config_mode);
    // Short passphrase rejected with inline error.
    rt.enqueue(Msg::WifiApStart);
    rt.step().unwrap();
    assert!(rt.state().wifi_ui.last_error.is_some());
    assert!(rt.state().wifi_ui.ap_config_mode);

    // Simulate active SoftAP snapshot -> active Hotspot card + bar metric renders cleanly.
    rt.enqueue(Msg::IwdUpdated(IwdSnapshot {
        adapters: rt.state().iwd.adapters.clone(),
        devices: vec![IwdDevice {
            path: String::from("/net/connman/iwd/0/3"),
            adapter_path: String::from("/net/connman/iwd/0"),
            name: String::from("wlan0"),
            powered: true,
            mode: IwdDeviceMode::Ap,
            access_point: Some(IwdAccessPointState {
                started: true,
                name: Some(String::from("Sina-Hotspot")),
                frequency_mhz: Some(5180),
                has_clients: true,
            }),
            ..IwdDevice::default()
        }],
        networks: Vec::new(),
        known_networks: Vec::new(),
    }));
    rt.step().unwrap();
    let ap_metric = rt.state().wifi_metric();
    assert!(ap_metric.joined_text().contains("5G"));
    let ap_buf = rt
        .rendered_buffer("bar-wifi-popup")
        .expect("Wi-Fi popup renders active Hotspot card");
    assert!(ap_buf.as_chunks::<4>().0.iter().any(|px| px[3] > 0));

    rt.enqueue(Msg::WifiApStop);
    rt.step().unwrap();
    assert!(rt.state().wifi_ui.pending_ap_stop_to_station.is_some());

    rt.enqueue(Msg::CloseWifiPopup);
    settle_ui_anims(&mut rt);
    assert!(!rt.state().wifi_ui.is_popup_visible());
}

#[test]
fn daemon_share_picker_popup_hides_without_cancelling_reopens_from_privacy_and_resets_region() {
    use crate::share_picker::bridge::{PickerBridgeRequest, serialize_request};
    use crate::share_picker::state::{PickerMsg, PickerTab};

    let mut rt = synthetic_rt();
    let req_path = std::env::temp_dir().join(format!(
        "sina-picker-daemon-test-{}.dat",
        std::process::id()
    ));
    let req = PickerBridgeRequest {
        reply_sock: String::new(),
        allow_token: true,
        env_outputs: String::from("4:DP-1:0:0:1920:1080;"),
        env_windows: String::from("42[HC>]obs[HT>]OBS Studio — Recording[HE>]18000006[HA>]"),
        env_workspaces: String::from("1[HN>]1:1[HM>]4:DP-1[HE>]2[HN>]1:3[HM>]4:DP-1[HE>]"),
    };
    std::fs::write(&req_path, serialize_request(&req)).unwrap();

    rt.enqueue(Msg::SharePickerRequestFile(
        req_path.to_string_lossy().into_owned(),
    ));
    settle_ui_anims(&mut rt);

    assert!(rt.state().share_picker.is_active());
    assert!(rt.state().share_picker.is_popup_open());
    let s = rt.state().share_picker.session.as_ref().unwrap();
    assert_eq!(s.monitors[0].name, "DP-1");
    assert_eq!(s.workspaces[0].name, "1");
    assert_eq!(s.workspaces[1].name, "3");
    let buf = rt
        .rendered_buffer("bar-share-picker-popup")
        .expect("daemon share picker popup renders");
    assert!(buf.as_chunks::<4>().0.iter().any(|px| px[3] > 0));

    // Clicking outside hides popup WITHOUT cancelling XDPH session.
    rt.enqueue(Msg::SharePicker(PickerMsg::Hide));
    settle_ui_anims(&mut rt);
    assert!(rt.state().share_picker.is_active());
    assert!(!rt.state().share_picker.is_popup_visible());
    assert!(rt.rendered_buffer("bar-share-picker-popup").is_none());

    let ptr = |x: f32, y: f32, button: Option<MouseButton>| PointerEvent {
        position: Point::new(LogicalPx(x), LogicalPx(y)),
        local_position: Point::new(LogicalPx(x), LogicalPx(y)),
        button,
        modifiers: Modifiers::default(),
    };

    // Left-clicking the Privacy pill re-opens the Share Picker popup cleanly.
    rt.enqueue(Msg::PrivacyBarPointerDown(ptr(
        1100.0,
        12.0,
        Some(MouseButton::Left),
    )));
    settle_ui_anims(&mut rt);
    assert!(rt.state().share_picker.is_popup_open());
    assert!(rt.rendered_buffer("bar-share-picker-popup").is_some());

    // Selecting a region via drag enables confirm, and ResetRegion clears it cleanly.
    rt.enqueue(Msg::SharePicker(PickerMsg::SelectTab(PickerTab::Region)));
    rt.enqueue(Msg::SharePicker(PickerMsg::StartRegionSelect));
    rt.enqueue(Msg::SharePicker(PickerMsg::RegionPointerDown(ptr(
        100.0,
        120.0,
        Some(MouseButton::Left),
    ))));
    rt.enqueue(Msg::SharePicker(PickerMsg::RegionPointerMove(ptr(
        500.0, 420.0, None,
    ))));
    rt.enqueue(Msg::SharePicker(PickerMsg::RegionPointerUp(ptr(
        500.0,
        420.0,
        Some(MouseButton::Left),
    ))));
    rt.step().unwrap();
    assert!(rt.state().share_picker.session.as_ref().unwrap().can_confirm());
    assert_eq!(
        rt.state().share_picker.session.as_ref().unwrap().formatted_selection().as_deref(),
        Some("[SELECTION]/region:DP-1@100,120,400,300")
    );
    rt.enqueue(Msg::SharePicker(PickerMsg::ResetRegion));
    rt.step().unwrap();
    assert!(!rt.state().share_picker.session.as_ref().unwrap().can_confirm());

    // Explicit Cancel ends the session completely.
    rt.enqueue(Msg::SharePicker(PickerMsg::Cancel));
    rt.step().unwrap();
    assert!(!rt.state().share_picker.is_active());
    assert!(rt.rendered_buffer("bar-share-picker-popup").is_none());
}
