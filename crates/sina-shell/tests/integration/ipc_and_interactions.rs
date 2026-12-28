//! IPC routing, overlay mutual exclusion, and interactive widget surface tests.

use sina_core::settings::SettingsSection;
use sina_shell::ShellMsg;
use sina_shell::ipc::parse_ipc_command;

use crate::support::{populate_sample_metrics, send_ipc, settle_ui_anims, synthetic_rt};

#[test]
fn ipc_parser_accepts_all_documented_targets_and_actions() {
    let cases = [
        "quick",
        "quick open",
        "quick close",
        "notif",
        "calendar",
        "telemetry",
        "mixer",
        "wifi",
        "bluetooth",
        "disk",
        "clipboard",
        "drun",
        "annotate",
        "zoom",
        "zoom in",
        "zoom out",
        "zoom reset",
        "zoom live",
        "lock",
        "lockscreen",
        "color-picker",
        "screenshot area",
        "screenshot window",
        "screenshot full",
        "force-kill",
        "caffeine",
        "caffeine on",
        "caffeine off",
        "close all",
    ];
    for raw in cases {
        assert!(
            parse_ipc_command(raw).is_some(),
            "IPC command must parse: {raw}"
        );
    }
    assert!(parse_ipc_command("   ").is_none());
}

#[cfg(all(
    feature = "widget-quick-menu",
    feature = "widget-telemetry",
    feature = "widget-wifi",
    feature = "widget-clipboard",
    feature = "widget-drun",
    feature = "widget-notifications",
    feature = "widget-clock",
    feature = "widget-audio",
    feature = "widget-bluetooth",
    feature = "widget-disk"
))]
#[test]
fn opening_popups_via_ipc_enforces_mutual_exclusion_and_close_all() {
    let mut rt = synthetic_rt();
    populate_sample_metrics(&mut rt);
    rt.step().expect("boot step");

    // Quick Menu opens.
    send_ipc(&mut rt, "quick");
    assert!(rt.rendered_buffer("bar-quick-menu").is_some());

    // Calendar opens and closes Quick Menu.
    send_ipc(&mut rt, "calendar");
    assert!(rt.rendered_buffer("bar-calendar-popup").is_some());
    assert!(rt.rendered_buffer("bar-quick-menu").is_none());

    // Wi-Fi opens and closes Calendar.
    send_ipc(&mut rt, "wifi");
    assert!(rt.rendered_buffer("bar-wifi-popup").is_some());
    assert!(rt.rendered_buffer("bar-calendar-popup").is_none());

    // Clipboard opens and closes Wi-Fi.
    send_ipc(&mut rt, "clipboard");
    assert!(rt.rendered_buffer("bar-clipboard-popup").is_some());
    assert!(rt.rendered_buffer("bar-wifi-popup").is_none());

    // Launcher (drun) opens and closes Clipboard.
    send_ipc(&mut rt, "drun");
    assert!(rt.rendered_buffer("bar-drun").is_some());
    assert!(rt.rendered_buffer("bar-clipboard-popup").is_none());

    // Close all closes every popup cleanly.
    send_ipc(&mut rt, "close all");
    assert!(rt.rendered_buffer("bar-drun").is_none());
    assert!(rt.rendered_buffer("bar-quick-menu").is_none());
    assert!(rt.rendered_buffer("bar-clipboard-popup").is_none());
}

#[test]
fn caffeine_ipc_toggles_and_sets_explicit_state() {
    let mut rt = synthetic_rt();
    rt.step().expect("boot");
    assert!(!rt.state().caffeine_active);

    send_ipc(&mut rt, "caffeine on");
    assert!(rt.state().caffeine_active);

    send_ipc(&mut rt, "caffeine off");
    assert!(!rt.state().caffeine_active);

    send_ipc(&mut rt, "caffeine");
    assert!(rt.state().caffeine_active);
}

#[test]
fn all_six_settings_sections_are_populated_when_all_features_enabled() {
    let mut rt = synthetic_rt();
    rt.step().expect("boot");

    let base_env = rt.state().build_host_env(&[], &[], &[]);
    let mut entries = Vec::new();
    rt.state().widgets.collect_settings(&base_env, &mut entries);

    // Every widget-contributed section (Appearance/Bar/Audio/Tools/Power/System) must be populated.
    assert!(
        entries
            .iter()
            .any(|e| e.section == SettingsSection::Appearance)
    );
    assert!(entries.iter().any(|e| e.section == SettingsSection::Bar));
    assert!(entries.iter().any(|e| e.section == SettingsSection::Audio));
    assert!(entries.iter().any(|e| e.section == SettingsSection::Tools));
    assert!(entries.iter().any(|e| e.section == SettingsSection::Power));
    assert!(entries.iter().any(|e| e.section == SettingsSection::System));
}

#[cfg(feature = "widget-share-picker")]
#[test]
fn share_picker_ipc_request_opens_and_renders_surface() {
    use widget_share_picker::bridge::{PickerBridgeRequest, serialize_request};

    let mut rt = synthetic_rt();
    rt.step().expect("boot");

    let tmp = std::env::temp_dir().join(format!("sina_share_req_{}.txt", std::process::id()));
    let req = PickerBridgeRequest {
        reply_sock: String::new(),
        allow_token: true,
        env_outputs: String::from("eDP-1"),
        env_windows: String::from("123456[HC>]foot[HT>]Terminal[HA>]foot[HE>]"),
        env_workspaces: String::from("1,2"),
    };
    std::fs::write(&tmp, serialize_request(&req)).expect("write share picker request");

    rt.enqueue(ShellMsg::SharePickerRequestFile(
        tmp.to_string_lossy().into_owned(),
    ));
    settle_ui_anims(&mut rt);

    assert!(rt.state().share_picker_active);
    assert!(rt.rendered_buffer("bar-share-picker-popup").is_some());

    send_ipc(&mut rt, "close all");
    let _ = std::fs::remove_file(&tmp);
}

#[cfg(all(
    feature = "widget-zoom",
    feature = "widget-annotate",
    feature = "widget-screenshot",
    feature = "widget-color-picker"
))]
#[test]
fn screen_tools_coexist_when_opening_screenshot_or_color_picker() {
    use waywi::prelude::{CaptureAlpha, ScreencopyFrame};

    let mut rt = synthetic_rt();
    rt.set_synthetic_screencopy(Some(ScreencopyFrame::from_rgba(
        4,
        4,
        CaptureAlpha::Opaque,
        [30, 40, 50, 255].repeat(4 * 4),
    )));
    rt.step().expect("boot");

    // Live zoom stays open when Annotate or Screenshot is invoked.
    send_ipc(&mut rt, "zoom live");
    assert!(rt.state().widgets.zoom.state.is_live());

    send_ipc(&mut rt, "annotate");
    assert!(rt.state().widgets.annotate.state.is_active());
    assert!(
        rt.state().widgets.zoom.state.is_live(),
        "opening Annotate must not close Live Zoom"
    );

    send_ipc(&mut rt, "screenshot area");
    assert!(rt.state().widgets.screenshot.state.is_open_or_capturing());
    assert!(
        rt.state().widgets.zoom.state.is_live(),
        "opening Screenshot must not close Live Zoom"
    );
    assert!(
        rt.state().widgets.annotate.state.is_active(),
        "opening Screenshot must not close Annotate"
    );

    // Opening Color Picker closes competing Screenshot, but preserves Zoom and Annotate.
    send_ipc(&mut rt, "colorpicker");
    assert!(rt.state().widgets.color_picker.state.is_open_or_capturing());
    assert!(!rt.state().widgets.screenshot.state.is_open_or_capturing());
    assert!(rt.state().widgets.zoom.state.is_live());
    assert!(rt.state().widgets.annotate.state.is_active());

    // Explicit `close all` still closes every active screen tool cleanly.
    send_ipc(&mut rt, "close all");
    assert!(!rt.state().widgets.zoom.state.is_open_or_capturing());
    assert!(!rt.state().widgets.annotate.state.is_active());
    assert!(!rt.state().widgets.color_picker.state.is_open_or_capturing());
}

#[cfg(feature = "widget-drun")]
#[test]
fn desktop_entries_file_watch_triggers_rescan_and_updates_drun() {
    use std::path::PathBuf;
    use std::sync::Arc;
    use waywi::prelude::{DesktopEntry, FileWatchEvent, FileWatchKind};

    let make_entry = |id: &str, name: &str| DesktopEntry {
        id: id.to_owned(),
        path: PathBuf::from(format!("/usr/share/applications/{id}")),
        name: name.to_owned(),
        generic_name: None,
        comment: None,
        icon: None,
        exec: Some(format!("/usr/bin/{name}")),
        try_exec: None,
        working_dir: None,
        terminal: false,
        no_display: false,
        hidden: false,
        dbus_activatable: false,
        startup_wm_class: None,
        categories: vec![String::from("Utility")],
        keywords: Vec::new(),
        mime_types: Vec::new(),
        only_show_in: Vec::new(),
        not_show_in: Vec::new(),
        actions: Vec::new(),
    };

    let mut rt = synthetic_rt();
    rt.step().expect("boot");

    // Seed initial desktop entries and open drun.
    rt.enqueue(ShellMsg::DesktopEntriesLoaded(Arc::from([make_entry(
        "alacritty.desktop",
        "Alacritty",
    )])));
    rt.step().expect("initial entries loaded");

    send_ipc(&mut rt, "open drun");
    assert!(rt.state().widgets.drun.state().is_open());
    assert_eq!(rt.state().widgets.drun.state().match_indices.len(), 1);

    // Simulating a newly installed .desktop file flags a debounced rescan.
    rt.enqueue(ShellMsg::DesktopEntriesChanged(FileWatchEvent {
        path: PathBuf::from("/usr/share/applications/neovim.desktop"),
        kind: FileWatchKind::Created,
    }));
    rt.step().expect("watch event");
    assert!(rt.state().desktop_rescan_pending);

    // Firing the debounced rescan runs the scan (inline on HeadlessRuntime) and clears pending.
    rt.enqueue(ShellMsg::RescanDesktopEntries);
    rt.step().expect("rescan completed");
    assert!(!rt.state().desktop_rescan_pending);
    assert!(!rt.state().desktop_scan_in_flight);
    assert!(rt.state().desktop_last_scan_at.is_some());

    // Delivering refreshed entries updates open drun matches immediately.
    rt.enqueue(ShellMsg::DesktopEntriesLoaded(Arc::from([
        make_entry("alacritty.desktop", "Alacritty"),
        make_entry("neovim.desktop", "Neovim"),
    ])));
    rt.step().expect("refreshed entries loaded");
    assert_eq!(rt.state().widgets.drun.state().match_indices.len(), 2);

    // Reopening drun while a rescan is pending triggers an immediate refresh.
    send_ipc(&mut rt, "close drun");
    rt.enqueue(ShellMsg::DesktopEntriesChanged(FileWatchEvent {
        path: PathBuf::from("/usr/share/applications/zed.desktop"),
        kind: FileWatchKind::Created,
    }));
    rt.step().expect("pending change while closed");
    assert!(rt.state().desktop_rescan_pending);

    send_ipc(&mut rt, "open drun");
    assert!(rt.state().widgets.drun.state().is_open());
    assert!(!rt.state().desktop_rescan_pending);
}

#[cfg(feature = "widget-lockscreen")]
#[test]
fn lockscreen_ipc_activates_and_cannot_be_bypassed_by_ipc_close() {
    let mut rt = synthetic_rt();
    rt.step().expect("boot");

    assert!(!rt.state().widgets.lockscreen.state.locked);
    send_ipc(&mut rt, "lock");
    assert!(rt.state().widgets.lockscreen.state.locked);

    // Security invariant: neither `close lock` nor `close all` may unlock the session.
    send_ipc(&mut rt, "close lock");
    assert!(rt.state().widgets.lockscreen.state.locked);
    send_ipc(&mut rt, "close all");
    assert!(rt.state().widgets.lockscreen.state.locked);
}

#[cfg(all(
    feature = "widget-lockscreen",
    feature = "widget-wallpaper",
    feature = "widget-quick-menu"
))]
#[test]
fn lockscreen_unlock_preserves_shared_wallpaper_asset_and_repaints() {
    use sina_shell::SinaDesktopWidget;
    use sina_shell::app::set_config_path_override;
    use sina_shell::registry::WidgetMsg;
    use waywi::prelude::*;

    // Seed a real 4x4 RGBA cyan (#28b4dc) PNG on disk and configure it as [wallpaper] path
    // (which [lockscreen] inherits by default, matching real user configs).
    const CYAN_4X4_PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 4, 8, 6,
        0, 0, 0, 169, 241, 158, 126, 0, 0, 0, 18, 73, 68, 65, 84, 120, 156, 99, 208, 216, 114, 231,
        63, 50, 102, 32, 93, 0, 0, 176, 7, 43, 113, 128, 144, 247, 172, 0, 0, 0, 0, 73, 69, 78, 68,
        174, 66, 96, 130,
    ];
    let pid = std::process::id();
    let tmp_png = std::env::temp_dir().join(format!("sina-lock-wp-test-{pid}.png"));
    let tmp_cfg = std::env::temp_dir().join(format!("sina-lock-wp-test-{pid}.toml"));
    std::fs::write(&tmp_png, CYAN_4X4_PNG).expect("write temp wallpaper png");
    let path_str = tmp_png.to_string_lossy().into_owned();
    std::fs::write(
        &tmp_cfg,
        format!("[wallpaper]\nenabled = true\npath = \"{path_str}\"\n"),
    )
    .expect("write temp config");

    set_config_path_override(Some(tmp_cfg.clone()));
    let mut rt = HeadlessRuntime::<SinaDesktopWidget>::new_with_renderer(
        Capabilities::new(),
        vec![OutputInfo {
            id: OutputId(1),
            name: Some(String::from("eDP-1")),
            logical_size: LogicalSize::new(px(1920.0), px(1080.0)),
            ..OutputInfo::default()
        }],
        RendererPreference::Software,
    )
    .expect("boot headless runtime with custom wallpaper");
    set_config_path_override(None);
    rt.step().expect("initial step");

    // In test builds, WallpaperWidget skips eager disk decode during init; trigger reload via
    // Settings text apply using the same file path.
    rt.enqueue(ShellMsg::Widget(WidgetMsg::QuickMenu(Box::new(
        widget_quick_menu::QuickMenuMsg::SettingTextFocus {
            key: "wallpaper.path",
            initial: path_str,
        },
    ))));
    rt.enqueue(ShellMsg::Widget(WidgetMsg::QuickMenu(Box::new(
        widget_quick_menu::QuickMenuMsg::SettingTextApply {
            key: "wallpaper.path",
        },
    ))));
    rt.step().expect("apply wallpaper path");

    let wp_asset_before = rt
        .state()
        .widgets
        .wallpaper
        .asset()
        .expect("wallpaper asset loaded");
    assert!(rt.rendered_buffer("desktop-wallpaper").is_some());

    // Lock with the shared wallpaper path, then authenticate via PAM to unlock.
    send_ipc(&mut rt, "lock");
    assert!(rt.state().widgets.lockscreen.state.locked);
    assert_eq!(
        rt.state().widgets.lockscreen.state.bg_asset.map(|a| a.id),
        Some(wp_asset_before.id),
        "lockscreen shares the deduplicated wallpaper AssetId"
    );

    rt.enqueue(ShellMsg::Widget(WidgetMsg::Lockscreen(Box::new(
        widget_lockscreen::LockscreenMsg::Pam(PamEvent::Authenticated),
    ))));
    rt.step().expect("unlock after PAM auth");

    assert!(!rt.state().widgets.lockscreen.state.locked);
    assert_eq!(
        rt.state().widgets.wallpaper.asset().map(|a| a.id),
        Some(wp_asset_before.id),
        "wallpaper asset handle must remain intact after unlock"
    );
    let buf = rt
        .rendered_buffer("desktop-wallpaper")
        .expect("desktop-wallpaper must remain rendered after unlock");
    // Verify the rendered wallpaper contains the actual bright cyan PNG pixels (BGRA), not crust.
    let has_wallpaper_cyan = buf
        .as_chunks::<4>()
        .0
        .iter()
        .any(|bgra| bgra[0] > 180 && bgra[1] > 140 && bgra[2] < 80);
    assert!(
        has_wallpaper_cyan,
        "desktop-wallpaper must render actual wallpaper pixels after unlock, not blank background"
    );

    let _ = std::fs::remove_file(&tmp_png);
    let _ = std::fs::remove_file(&tmp_cfg);
}
