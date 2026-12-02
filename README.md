# sina-desktop-widget

A native Wayland desktop bar, popup suite, and overlay toolkit built in Rust with [`waywi`](https://crates.io/crates/waywi) and styled in Catppuccin Mocha.

## Features

- **Top Bar (`24px`)**
  - Hyprland workspaces, active window marquee, notification ticker & status pill, MPRIS player with spinning album art, real-time audio FFT visualizer, system tray (`StatusNotifierItem`), and responsive telemetry metrics (Audio, CPU, Memory, Network, GPU, Disk, Bluetooth, Clock).
- **Native Popups**
  - **Notification Center**: XDG v1.2 actions, DND toggle, sound cues, and lazy disk persistence.
  - **Clipboard & Caffeine**: text/image history, pinning, `MetadataOnly` password-manager skip, Incognito pause mode, heuristic secret masking with Polkit-gated reveal, and idle inhibit.
  - **Audio Mixer**: master/mic volume, device/port/profile switching, balance, and per-app stream routing (PipeWire).
  - **Bluetooth & Storage**: BlueZ pairing/agent/controls and UDisks2 mount/unmount/LUKS unlock.
  - **Telemetry, Media & Quick Menu**: live CPU/RAM/Network/GPU graphs, MPRIS seek/controls, calendar, power controls, toolbox, and live settings drawer.
- **Minimal `24px` Powerline Strips**
  - **`drun` Launcher**: native desktop entry search & launch.
  - **PolicyKit1 Agent**: drop-in replacement for `hyprpolkitagent` over `Dbus::polkit_agent` (disable other session polkit agents to avoid conflicts).
  - **Force-Kill**: native Hyprland `SIGKILL (-9)` confirmation strip for the active window.
- **Screen Tools**
  - Screenshot (`area`, `window`, `full`), Screen Annotation (mouse/tablet), Magnifier / Hyprland live zoom, and Pixel Color Picker.
- **Desktop Surfaces**
  - Native Wayland wallpaper and animated desktop sprite.

## CLI & IPC

Start the daemon with no arguments, or send commands to the running instance:

```bash
sina-desktop-widget                         # Start daemon
sina-desktop-widget [toggle|open|close] <target>
```

Common targets:
- **Overlays & Popups**: `drun`, `notifications`, `dnd`, `clipboard`, `caffeine`, `visualizer`, `volume`, `bluetooth`, `disk`, `mpris`, `quick`, `toolbox`, `calendar`, `all`
- **Screen Tools & Strips**: `annotate`, `colorpicker`, `zoom [in|out|reset|live]`, `screenshot [area|window|full]`, `force-kill`

Run `sina-desktop-widget --help` for all aliases and flags.

## Configuration

Settings are stored at `~/.config/sina-desktop-widget/config.toml` and hot-reload automatically on save (also editable via the Quick Menu settings drawer).

Environment overrides:
- `SINA_RENDERER=auto|gpu|software`
- `SINA_MEMORY=balanced|low|ultra-low`

## Requirements

- Rust (edition 2024)
- Wayland compositor with layer-shell (Hyprland IPC supported)
- System services: PipeWire, D-Bus, NetworkManager, BlueZ, UDisks2, Polkit (`pkcheck`)
- Fonts: `MesloLGS Nerd Font` and `BlexMono Nerd Font`

## Build & Test

```bash
cargo build --release
cargo run --release
cargo test -- --test-threads=1
```

## Layout

```text
src/
├── main.rs        # Entry point & Application wiring
├── theme.rs       # Catppuccin Mocha palette, metrics, fonts
├── app/           # State, IPC parser, config, handlers, formatters
├── modules/       # Top-bar modules (left, right, tray, mpris, visualizer, clock)
├── widgets/       # Popups, 24px Powerline strips, screen tools, desktop surfaces
└── tests/         # Headless render, interaction, and formatting tests
```
