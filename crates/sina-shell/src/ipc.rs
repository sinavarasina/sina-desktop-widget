//! External Unix control socket command parser for keybind and CLI triggers.

use sina_core::types::IpcAction;

use crate::app::ShellMsg;

pub const CONTROL_SOCKET_NAME: &str = "sina-desktop-widget";

/// Share picker handoff prefix accepted on the control socket.
pub const SHARE_PICKER_IPC_PREFIX: &str = "share-picker-req ";

/// Formatted CLI usage and IPC command reference printed by `sina-desktop-widget --help`.
pub const CLI_HELP_TEXT: &str = "\
sina-desktop-widget — Modular native Wayland desktop bar & widget suite (WayWi)

USAGE:
  sina-desktop-widget                       Start the desktop widget daemon
  sina-desktop-widget --share-picker        Run standalone Hyprland XDPH share picker
  sina-desktop-widget [ACTION] <TARGET>     Send an IPC command to the running instance
  sina-desktop-widget help | -h | --help    Show this help message
  sina-desktop-widget version | -V          Show version information

ACTIONS:
  toggle <target>                           Toggle target (default when action is omitted)
  open | show <target>                      Open / enable target
  close | hide [target]                     Close target (defaults to 'all')

WIDGET TARGETS (with aliases):
  drun          (launcher, app, apps)       Application launcher bar
  notifications (notification, notif, nc)   Notification center popup
  dnd                                       Toggle Do Not Disturb
  clipboard     (clip)                      Clipboard history popup
  caffeine      (awake, inhibit)            Idle-inhibit / Keep-Awake toggle
  idle          (pause | resume)            Pause or resume idle management
  lock          (lockscreen)                Activate native Wayland session lockscreen
  dpms          (on | off)                  Toggle display output power (DPMS)
  visualizer    (viz, spectrum)             Audio FFT visualizer toggle
  volume        (audio, mixer, vol)         Audio mixer & routing popup
  battery       (bat, pwr)                  Battery power graph & profile popup
  bluetooth     (bt)                        Bluetooth device manager popup
  wifi          (wlan, wireless)            Wi-Fi manager popup (iwd / NetworkManager)
  disk          (disks, udisks, storage)    Mounted disks & UDisks2 popup
  mpris         (media, player)             Media player controller popup
  quick         (quickmenu, menu, power)    Quick Menu / Settings / Power drawer
  toolbox       (tools, tool)               Quick Menu Toolbox strip
  calendar      (cal)                       Calendar popup
  all                                       Close all open popups / overlays

SCREEN TOOLS & SUBCOMMANDS:
  annotate      (draw, sketch, paint)       Screen annotation & drawing overlay
  colorpicker   (picker, color, eyedropper) Pixel loupe color picker (HEX/RGB)
  zoom          (magnifier, mag)            Screen magnifier overlay
    zoom in | +                             Zoom in
    zoom out | -                            Zoom out
    zoom reset | center                     Reset zoom & pan
    zoom live                               Toggle Hyprland native live zoom
  screenshot    (shot, ss)                  Interactive screenshot overlay
    screenshot area | region                Area selection capture
    screenshot window | win                 Window capture
    screenshot full | screen | output       Instant full-screen capture
  force-kill    (forcekill, kill)           Confirm SIGKILL (-9) on active Hyprland window

ENVIRONMENT VARIABLES:
  SINA_DESKTOP_WIDGET_CONFIG=/path/to.toml  Override config.toml path
  SINA_RENDERER=auto|gpu|software           Override configured renderer backend
  SINA_MEMORY=balanced|low|high             Override configured memory profile";

/// Parses a single newline-trimmed command from `Control::socket` into a [`ShellMsg`].
#[must_use]
pub fn parse_ipc_command(raw: &str) -> Option<ShellMsg> {
    let raw_trimmed = raw.trim();
    if let Some(req_path) = raw_trimmed.strip_prefix(SHARE_PICKER_IPC_PREFIX) {
        let p = req_path.trim();
        if !p.is_empty() {
            return Some(ShellMsg::SharePickerRequestFile(p.to_owned()));
        }
        return None;
    }

    let trimmed = raw_trimmed.to_ascii_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    let cleaned = trimmed.trim_start_matches('-');
    let mut parts = cleaned.split_whitespace();
    let first = parts.next()?;
    let second = parts.next();
    let rest: Vec<&str> = parts.collect();

    // Direct zoom subcommands (`zoom in | out | reset | live | stream`).
    if matches!(first, "zoom" | "magnifier" | "mag")
        && let Some(sub @ ("in" | "+" | "out" | "-" | "reset" | "center" | "live" | "stream")) =
            second
    {
        return Some(ShellMsg::IpcControl {
            target: String::from("zoom"),
            action: IpcAction::Toggle,
            args: sub.to_owned(),
        });
    }

    // Direct screenshot mode subcommands (`screenshot area | window | full`).
    if matches!(first, "screenshot" | "shot" | "ss")
        && let Some(sub @ ("area" | "region" | "window" | "win" | "full" | "screen" | "output")) =
            second
    {
        return Some(ShellMsg::IpcControl {
            target: String::from("screenshot"),
            action: IpcAction::Open,
            args: sub.to_owned(),
        });
    }

    // Direct idle & DPMS subcommands (`idle pause | resume`, `dpms on | off`).
    if first == "idle"
        && let Some(sub @ ("pause" | "resume")) = second
    {
        return Some(ShellMsg::IpcControl {
            target: String::from("idle"),
            action: IpcAction::Toggle,
            args: sub.to_owned(),
        });
    }
    if first == "dpms"
        && let Some(sub @ ("on" | "off" | "wake" | "sleep")) = second
    {
        return Some(ShellMsg::IpcControl {
            target: String::from("dpms"),
            action: IpcAction::Toggle,
            args: sub.to_owned(),
        });
    }

    let (action, target, args) = match (first, second) {
        ("toggle", Some(t)) => (IpcAction::Toggle, t, rest.join(" ")),
        ("open" | "show", Some(t)) => (IpcAction::Open, t, rest.join(" ")),
        ("close" | "hide", Some(t)) => (IpcAction::Close, t, rest.join(" ")),
        ("close" | "hide", None) => (IpcAction::Close, "all", String::new()),
        (t, None) => (IpcAction::Toggle, t, String::new()),
        (t, Some(sub)) => {
            let mut all_args = Vec::with_capacity(1 + rest.len());
            all_args.push(sub);
            all_args.extend(rest);
            (IpcAction::Toggle, t, all_args.join(" "))
        }
    };

    Some(ShellMsg::IpcControl {
        target: target.to_owned(),
        action,
        args,
    })
}
