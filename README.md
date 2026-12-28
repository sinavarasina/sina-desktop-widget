# sina-desktop-widget

A modular, native Wayland desktop shell, top bar, popup suite, and overlay toolkit built in Rust with [`waywi`](https://crates.io/crates/waywi).

Organized as a **32-crate Cargo workspace** where every widget is an independent crate registered declaratively into the main MVU shell (`sina-shell`).

## Highlights

- **24px Powerline Top Bar**
  - Custom/optional launcher logo, system info reel, Hyprland workspaces, active window marquee (with systemd-run memory booster), notification ticker & status pill, camera/mic/screen-share privacy indicator, real-time audio FFT/oscilloscope visualizer, MPRIS player with spinning album art, clipboard pill, system tray (`StatusNotifierItem`), and responsive telemetry metrics (Audio, CPU, Memory, Network, optional Battery, GPU, Disk, Bluetooth, Wi-Fi, Clock).
- **8 Dynamic Color Palettes**
  - Switch live from the Quick Menu Settings drawer or `config.toml` (`[theme] palette`):
    **Catppuccin Mocha**, **Monotone**, **Tokyo Night**, **Gruvbox Dark**, **Nord**, **Rosé Pine**, **Kanagawa**, and **Everforest Dark**.
  - Visualizer palettes adapt dynamically to the active theme (`theme_gradient`, `accent_mono`, `monotone`, `spectrum`).
- **Native Popups & Quick Menu Hub**
  - **Notification Center**: XDG Notifications v1.2 actions, Do Not Disturb, sound cues, lazy persistence.
  - **Clipboard & Caffeine**: text/image history, pinning, password-manager skip (`MetadataOnly`), Incognito pause, heuristic secret masking with Polkit-gated reveal, and idle inhibit.
  - **Audio Mixer**: master/mic volume, device/port/profile switching, balance, per-app stream routing (PipeWire).
  - **Battery & Power Profiles** (optional `widget-battery`, auto-hidden on desktops without batteries): compact `X%` + realtime `W` bar cell placed right of Network, with a click popup showing a live Watt-over-time graph, hardware health/cycles, and `power-profiles-daemon` switching.
  - **Wi-Fi, Bluetooth & Storage**: Dual-backend **`iwd` (default) + `NetworkManager` fallback** Wi-Fi manager (`wifi-iwd` / `wifi-nm` features) with `2.4 GHz` / `5 GHz` / `6 GHz` band & channel inspection, band filter, multi-interface selector, SoftAP/Hotspot, and NM VPN/WireGuard toggles; BlueZ pairing & agent prompts; UDisks2 mount/unmount/LUKS unlock.
  - **Telemetry, Media & Quick Menu**: live CPU/RAM/Net/GPU graphs, MPRIS seek & controls, calendar, power/boot controls, toolbox, and a 6-tab live Settings drawer (`General`, `Bar`, `Audio`, `Tools`, `System`, `Desktop`).
- **24px Powerline Strips & Screen Tools**
  - **`drun` Launcher**: native desktop entry search and launch.
  - **PolicyKit1 Agent**: drop-in replacement for `hyprpolkitagent` over `Dbus::polkit_agent` with volatile secret zeroization.
  - **Force-Kill**: native Hyprland `SIGKILL (-9)` confirmation strip for the active window.
  - **Native Lockscreen (`widget-lockscreen`)**: Built-in Wayland `ext-session-lock-v1` lockscreen with `waywi::pam` authentication, `fprintd` fingerprint verification, themed clock/battery/MPRIS controls, and wallpaper dimming.
  - **Screen Tools**: Screenshot (`area`, `window`, `full`), Screen Annotation (mouse/tablet, highlighter & pixel eraser), Magnifier (`snapshot` / Hyprland `live` zoom), Pixel Color Picker, and Hyprland XDPH Share Picker (`--share-picker`).
- **Optional Embedded Assets & Desktop Surfaces**
  - Default build includes all 29 widgets plus embedded logo, embedded wallpaper, and the desktop sprite.
  - Slim build (`--no-default-features --features core-widgets`) compiles all core widgets with **zero embedded logo/wallpaper/desktop-sprite assets** so you can supply your own `[bar] logo_path` and `[wallpaper] path`.

## CLI & IPC

Start the daemon with no arguments, or send commands to the running instance:

```bash
sina-desktop-widget                         # Start daemon
sina-desktop-widget --share-picker          # Standalone Hyprland XDPH share picker
sina-desktop-widget [ACTION] <TARGET>       # Send IPC command (toggle | open | close)
```

Common targets:
- **Popups & Overlays**: `drun`, `notifications`, `dnd`, `clipboard`, `caffeine`, `lock`, `visualizer`, `volume`, `battery`, `wifi`, `bluetooth`, `disk`, `mpris`, `quick`, `toolbox`, `calendar`, `all`
- **Screen Tools & Strips**: `annotate`, `colorpicker`, `zoom [in|out|reset|live]`, `screenshot [area|window|full]`, `force-kill`

Run `sina-desktop-widget --help` for the full list of targets, aliases, and environment variables.

## Configuration

Settings live at `~/.config/sina-desktop-widget/config.toml` and hot-reload automatically when edited on disk or through the Quick Menu Settings drawer.

Environment overrides:
- `SINA_DESKTOP_WIDGET_CONFIG=/path/to/config.toml`
- `SINA_RENDERER=auto|gpu|software`
- `SINA_MEMORY=balanced|low|high`

See [`docs/configuration.md`](docs/configuration.md) for the complete reference.

## Build & Feature Profiles

```bash
# Default full build (all 29 widgets + embedded logo/wallpaper + desktop sprite)
cargo build --release

# Slim build (all core widgets, zero embedded logo/wallpaper/desktop-sprite)
cargo build --release --no-default-features --features core-widgets

# Minimal custom bar (pick only the widgets & Wi-Fi backend you want)
cargo build --release --no-default-features --features "widget-workspaces,widget-clock,widget-wifi,wifi-nm"

# Run full workspace test suite
cargo test --workspace --all-features -- --test-threads=1
```

## Workspace Layout

```text
crates/
├── sina-core/              # Shared config (TomlDoc), 8 ColorPalettes, Widget trait, anim, sounds, secrets
├── sina-ui/                # Reusable theme tokens, Powerline separators, popup shell, reel, tooltip
├── sina-shell/             # Main MVU glue binary (`sina-desktop-widget`) + register_widgets! macro
└── widget-*/               # 29 self-contained widget crates (owning their state, views, config, & assets)
    ├── widget-workspaces   ├── widget-sysinfo        ├── widget-window-info   ├── widget-notifications
    ├── widget-privacy      ├── widget-visualizer     ├── widget-mpris         ├── widget-clipboard
    ├── widget-tray         ├── widget-audio          ├── widget-telemetry     ├── widget-battery
    ├── widget-wifi         ├── widget-bluetooth      ├── widget-disk          ├── widget-clock
    ├── widget-drun         ├── widget-annotate       ├── widget-zoom          ├── widget-color-picker
    ├── widget-screenshot   ├── widget-polkit         ├── widget-force-kill    ├── widget-share-picker
    ├── widget-wallpaper    ├── widget-desktop-sprite ├── widget-quick-menu    ├── widget-idle
    └── widget-lockscreen
```

## Requirements

- Rust toolchain (edition 2024, MSRV 1.89)
- Wayland compositor with `wlr-layer-shell` (Hyprland IPC supported)
- Optional system services per enabled widget: PipeWire, D-Bus, `iwd` / NetworkManager, BlueZ, UDisks2, Polkit (`pkcheck`)
- Default fonts: `MesloLGS Nerd Font` and `BlexMono Nerd Font` (configurable via `[bar] font_ui` / `font_mono`)

## Documentation

- [`docs/architecture.md`](docs/architecture.md) — Workspace layering, MVU widget contract, hydration, and IPC architecture
- [`docs/configuration.md`](docs/configuration.md) — Complete `config.toml` schema, color palettes, and environment overrides
- [`docs/creating-a-widget.md`](docs/creating-a-widget.md) — Step-by-step guide to creating and registering a new widget crate
