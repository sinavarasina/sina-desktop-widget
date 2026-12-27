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
