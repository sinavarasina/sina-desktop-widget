# Configuration Reference

`sina-desktop-widget` stores its configuration in TOML format at:

```text
~/.config/sina-desktop-widget/config.toml
```

Changes saved to disk hot-reload automatically without restarting the daemon, and all runtime settings can also be edited live in the Quick Menu Settings drawer. Unknown sections and custom keys in `config.toml` are preserved on save.

## Environment Overrides

| Variable | Values | Description |
| --- | --- | --- |
| `SINA_DESKTOP_WIDGET_CONFIG` | `/path/to/config.toml` | Overrides the config file path for startup and hot-reload. |
| `SINA_RENDERER` | `auto` \| `gpu` \| `software` | Overrides `[general] renderer` at startup. |
| `SINA_MEMORY` | `balanced` \| `low` \| `high` | Overrides `[general] memory_profile` at startup. |

---

## `[theme]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `color_scheme` | string | `"system"` | Appearance mode: `system` (follows Freedesktop `org.freedesktop.portal.Settings` `org.freedesktop.appearance` `color-scheme` with `GTK_THEME`/`COLORFGBG` fallback), `dark`, or `light`. |
| `palette` | string | `"catppuccin_mocha"` | Active color palette preset (automatically resolves its Dark or Light counterpart). |
| `edge_style` | string | `"sharp"` | Edge style: `sharp` or `rounded`. |
| `rounded_strength` | int (`0..=200`) | `100` | Corner radius multiplier percentage when `edge_style = "rounded"`. |
| `shadow_strength` | int (`0..=100`) | `60` | Drop shadow, inset shadow, and text shadow intensity percentage (`0` disables shadows). |

### Available Color Palettes

Each palette family provides paired Dark and Light variants selected automatically via `[theme] color_scheme`:

| Config Value | Display Name | Dark / Light Variants |
| --- | --- | --- |
| `catppuccin_mocha` | Catppuccin | Mocha (dark) / Latte (light) — default |
| `monotone` | Monotone | Minimal high-contrast neutral grayscale |
| `tokyo_night` | Tokyo Night | Night (dark) / Day (light) |
| `gruvbox_dark` | Gruvbox | Gruvbox Dark / Gruvbox Light |
| `nord` | Nord | Polar Night (dark) / Snow Storm (light) |
| `rose_pine` | Rose Pine | Rose Pine (dark) / Rose Pine Dawn (light) |
| `kanagawa` | Kanagawa | Wave (dark) / Lotus (light) |
| `everforest_dark` | Everforest | Everforest Dark / Everforest Light |

---

## `[general]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `renderer` | string | `"auto"` | Renderer backend: `auto`, `gpu`, or `software` (restart required). |
| `memory_profile` | string | `"balanced"` | WayWi memory profile: `balanced`, `low_memory` (`low`), or `high_throughput` (`high`) (restart required). |
| `animations_enabled` | bool | `true` | Enables popup reveal and UI transitions. |
| `popup_anim_ms` | int (`80..=500`) | `160` | Duration of popup open/close animations in milliseconds. |
| `respect_reduced_motion` | bool | `true` | Honors desktop portal `reduced-motion` preference. |

---

## `[bar]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `font_ui` | string | `"MesloLGS Nerd Font"` | Primary UI sans/nerd font family. |
| `font_mono` | string | `"BlexMono Nerd Font"` | Monospace font family for metrics, clocks, and technical values. |
| `logo_path` | string | `""` | Custom PNG/SVG launcher logo path. When empty, auto-detects the host Linux distribution's built-in logo via `/etc/os-release` (`LOGO`, `ID`, `ID_LIKE`) and standard XDG icon/pixmap paths, falling back to the optional `embedded-logo` asset or the Linux Tux penguin glyph. |
| `logo_tint` | string | `"none"` | Theme tint mode for the launcher logo: `none` (original colors), `accent`, or `text`. |

---

## `[widgets]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `show_logo` | bool | `true` | Show left-edge launcher logo button. |
| `show_sysinfo` | bool | `true` | Show OS / kernel / uptime reel. |
| `show_workspaces` | bool | `true` | Show Hyprland workspace strip. |
| `show_window_info` | bool | `true` | Show active window marquee & booster controls. |
| `show_notifications` | bool | `true` | Show notification ticker & badge. |
| `show_privacy` | bool | `true` | Show active camera/mic/screen-share privacy pill. |
| `show_mpris` | bool | `true` | Show MPRIS media pill. |
| `show_clipboard` | bool | `true` | Show clipboard history pill. |
| `show_tray` | bool | `true` | Show `StatusNotifierItem` system tray. |
| `show_visualizer` | bool | `true` | Show real-time audio visualizer in the center bar. |
| `right_metrics` | string | `"audio:bar,cpu:bar,memory:bar,network:bar,battery:bar,gpu:drawer,disk:drawer,wifi:drawer,bluetooth:drawer"` | Comma-separated `<id>:<bar|drawer|hidden>` ordering for right-bar metrics (`battery` auto-hides on desktops without battery hardware when `auto_hide_when_absent = true`). |

---

## `[audio]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `xdg_sounds_enabled` | bool | `true` | Master switch for XDG sound theme feedback. |
| `ui_feedback_sounds` | bool | `true` | Play subtle clicks/pops on UI actions. |
| `notification_sounds` | bool | `true` | Play chimes on incoming notifications. |
| `sound_volume_pct` | int (`0..=100`) | `70` | Sound feedback volume percentage. |
| `volume_step_pct` | int (`1..=20`) | `5` | Scroll/step increment for audio volume adjustments. |
| `max_volume_pct` | int (`100..=150`) | `100` | Maximum allowed sink volume percentage. |
| `visualizer_palette` | string | `"theme_gradient"` | Visualizer palette: `theme_gradient`, `accent_mono`, `monotone`, or `spectrum`. |
| `visualizer_gradient` | bool | `true` | Enable multi-stop color gradient across visualizer bars/waveforms (`false` uses uniform solid color). |
| `visualizer_gain_pct` | int (`70..=150`) | `100` | Visualizer input gain percentage. |

---

## `[visualizer]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `mode` | string | `"bars"` | Visualization mode: `bars`, `mirror`, `wave`, or `oscilloscope`. |
| `palette` | string | `"theme_gradient"` | Color mode: `theme_gradient`, `accent_mono`, `monotone`, or `spectrum`. Legacy values (`mocha`, `mauve`, `minimal_neutral`, `rainbow`) are automatically mapped. |
| `bar_count` | int (`8..=64`) | `16` | Number of FFT spectrum bars. |
| `sensitivity_pct` | int (`25..=300`) | `100` | Input gain multiplier in percent. |
| `smoothing_pct` | int (`0..=90`) | `55` | Temporal smoothing factor in percent. |

---

## `[clock]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `format_24h` | bool | `true` | Use 24-hour (`HH:MM`) clock format; `false` uses 12-hour AM/PM. |
| `show_seconds` | bool | `false` | Display seconds in the top-bar clock. |
| `week_starts_monday` | bool | `true` | Start calendar grid on Monday (`true`) or Sunday (`false`). |

---

## `[telemetry]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `poll_interval_secs` | int (`1..=10`) | `1` | Sampling interval for CPU, memory, and network telemetry. |
| `disk_poll_secs` | int (`2..=60`) | `5` | Sampling interval for disk usage telemetry. |
| `history_samples` | int (`30..=180`) | `60` | Number of points retained in live telemetry sparkline graphs. |
| `temp_unit` | string | `"celsius"` | Temperature unit: `celsius` (`C`) or `fahrenheit` (`F`). |

---

## `[battery]` (when `widget-battery` feature is enabled)

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Enable the battery bar metric and click popup. |
| `auto_hide_when_absent` | bool | `true` | Automatically hide the bar cell on desktop machines with no battery hardware. |
| `poll_interval_secs` | int (`1..=30`) | `2` | Sampling interval for `/sys/class/power_supply` telemetry and Watt graph history. |
| `low_threshold_pct` | int (`5..=45`) | `20` | Discharging percentage below which warning accents activate. |
| `critical_threshold_pct` | int (`3..=30`) | `10` | Discharging percentage below which critical red accents activate. |

---

## `[wifi]` (when `widget-wifi` feature is enabled)

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `backend` | string | `"auto"` | Wi-Fi D-Bus backend preference: `auto` (prefers `iwd`, automatically falls back to `NetworkManager` when `iwd` is off), `iwd`, or `networkmanager` (`nm`). Both backends can also be toggled at compile time via Cargo features `wifi-iwd` and `wifi-nm`. |

---

## `[notifications]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `dnd` | bool | `false` | Do Not Disturb mode. |
| `max_history` | int (`10..=200`) | `50` | Maximum archived notifications retained. |
| `toast_timeout_secs` | int (`2..=30`) | `5` | Default auto-dismiss timeout for normal toasts. |

---

## `[clipboard]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `max_items` | int (`10..=200`) | `50` | Maximum clipboard history entries kept in memory/disk. |
| `incognito` | bool | `false` | Pause recording new clipboard copies when enabled. |
| `mask_secrets` | bool | `true` | Mask heuristic secrets/tokens until Polkit-verified reveal. |

---

## `[screenshot]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `save_dir` | string | `""` | Custom save directory (defaults to `XDG_PICTURES_DIR/Screenshots`). |
| `delay_ms` | int (`0..=10000`) | `0` | Delay before capture in milliseconds. |
| `include_cursor` | bool | `false` | Include mouse cursor in captures. |
| `auto_copy` | bool | `true` | Automatically copy captured screenshot to clipboard. |

---

## `[zoom]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `default_pct` | int (`150..=800`) | `200` | Initial magnifier zoom level in percent. |
| `step_pct` | int (`10..=100`) | `25` | Zoom increment per scroll/hotkey step. |

---

## `[annotate]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `default_stroke_px` | int (`1..=24`) | `4` | Initial brush thickness in logical pixels. |
| `default_color` | string | `"red"` | Initial stroke accent (`red`, `yellow`, `green`, `blue`, `mauve`, `white`). |

---

## `[drun]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `max_results` | int (`4..=24`) | `8` | Maximum desktop applications shown in the launcher strip. |
| `terminal` | string | `"foot"` | Terminal command used to launch `Terminal=true` desktop entries. |

---

## `[mpris]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `spin_album_art` | bool | `true` | Rotate album art thumbnail while playing. |
| `max_title_chars` | int (`12..=48`) | `24` | Maximum characters shown in the top-bar media pill. |

---

## `[wallpaper]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Enable the native Wayland wallpaper surface. |
| `path` | string | `""` | Custom wallpaper image path. When empty, uses the optional `embedded-wallpaper` asset if compiled in, or renders a subtle themed backdrop. |
| `fit` | string | `"cover"` | Scaling mode: `cover`, `contain`, `stretch`, or `center`. |
| `dim_percent` | int (`0..=70`) | `0` | Optional dimming intensity percentage applied directly via `Image::tint`. |
| `theme_tint` | bool | `false` | Blend a subtle theme accent mood tint onto the wallpaper image. |

---

## `[lockscreen]` (when `widget-lockscreen` feature is enabled)

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `pam_service` | string | `""` | Linux-PAM service name (auto-probes `swaylock` / `hyprlock` / `login` when empty). |
| `fingerprint` | bool | `true` | Enable `fprintd` fingerprint verification when hardware and enrolled fingers are auto-detected. |
| `show_media` | bool | `true` | Show compact MPRIS playback controls on the lockscreen. |
| `wallpaper_dim_percent` | int (`0..=85`) | `45` | Background dimming percentage applied to the lockscreen wallpaper. |
| `wallpaper_path` | string | `""` | Optional custom lockscreen wallpaper path (inherits `[wallpaper] path` when empty). |

---

## `[desktop_sprite]` (when `widget-desktop-sprite` feature is enabled)

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Enable the animated desktop sprite overlay. |
| `rotate_interval_secs` | int (`10..=3600`) | `180` | Idle interval before switching to the next sprite pose. |
| `opacity_pct` | int (`20..=100`) | `100` | Sprite opacity percentage. |

---

## Example `config.toml`

```toml
[theme]
palette = "monotone"

[general]
renderer = "auto"
memory_profile = "balanced"
animations_enabled = true
popup_anim_ms = 160

[bar]
font_ui = "MesloLGS Nerd Font"
font_mono = "BlexMono Nerd Font"
logo_path = "/home/user/.config/sina-desktop-widget/logo.svg"

[visualizer]
mode = "bars"
palette = "monotone"
bar_count = 20

[wallpaper]
enabled = true
path = "/home/user/Pictures/wallpaper.png"
fit = "cover"
```
