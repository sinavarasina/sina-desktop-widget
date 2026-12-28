# Architecture

`sina-desktop-widget` is structured as a strict 3-layer acyclic Cargo workspace built around the Model-View-Update (MVU) architecture of `waywi`.

## Workspace Layering (3-Layer DAG)

```text
Layer 2 (Binary Glue)     crates/sina-shell
                               │  depends on sina-core, sina-ui, optional widget-* crates
                               ▼
Layer 1 (Widget Crates)   crates/widget-*   (28 independent crates, zero sibling edges)
                               │  depends on sina-core, optional sina-ui
                               ▼
Layer 0 (Foundations)     crates/sina-ui ──► crates/sina-core ──► waywi
```

- **`sina-core`**: Pure shared contracts and infrastructure with no UI components:
  - `palette`: 8 curated `ColorPalette` presets (`ColorPaletteId`) and semantic `PaletteRole` lookups.
  - `config`: Zero-dependency `TomlDoc` parser/writer, `RendererMode`, `MemoryProfile`, and right-metric layout slots.
  - `widget`: The core `Widget` trait, `HostEnv`, `WidgetCtx`, `RuntimeBridge`, `WidgetEffect`, `HostAction`, `SystemEvent`, and `AppEvent`.
  - `settings`: Declarative `SettingEntry`, `SettingControl`, `SettingValue`, `QuickSettingTile`, and `ToolboxEntry` schemas.
  - `anim`, `asset`, `fs_util`, `layout`, `secret`, `sounds`, `types`: Deterministic animations, bounded LRU asset cache, atomic file writes, volatile secret zeroization, and XDG sound cues.
- **`sina-ui`**: Pure reusable WayWi UI primitives parameterized over `&ColorPalette` and `&ThemeFonts`:
  - Powerline chevrons (`separators`), bar metric slots (`metric`), rolling digit reels (`reel`), popup chrome (`popup_shell`), scrollable views (`scrollbar`), floating tooltips (`tooltip`), and text truncation (`text`).
- **`crates/widget-*`**: 28 self-contained widget crates. Widgets **never depend on sibling widget crates**; any cross-widget communication flows through `HostAction` and `AppEvent` routed by `sina-shell`.
- **`sina-shell`**: Thin MVU binary crate (`sina-desktop-widget`) that owns:
  - `SinaDesktopWidget` (`waywi::Application`) and `ShellState`
  - Shared single-producer runtime subscriptions (Hyprland, PipeWire, CPU/GPU/Memory/Network/Battery/Disk/Sensors/Time, NetworkManager/`iwd`/networkd, BlueZ, UDisks2, Power Profiles Daemon, Control socket, Config file watcher)
  - Declarative `register_widgets!` macro (`crates/sina-shell/src/registry.rs`)
  - Powerline top bar composition (`crates/sina-shell/src/bar.rs`)

## The `Widget` Contract

Every widget crate implements `sina_core::widget::Widget`:

- `const ID: &'static str` — Stable identifier used for overlay coordination and IPC routing.
- `type Msg` — Widget-private MVU message enum wrapped into `ShellMsg::Widget(WidgetMsg::<Variant>(Box<M>))`.
- **Lifecycle**: `init`, `hydrate` (stage-2 deferred startup), `reload_config`, `write_config`, `reset_config`.
- **Updates**: `update` (private messages), `on_system_event` (shared runtime snapshots), `on_app_event` (cross-widget broadcasts such as `PaletteChanged`, `ColorPicked`, `DesktopEntriesLoaded`, or `SyntheticNotification`), `on_ipc`, `advance_animations`.
- **Views & Surfaces**: `bar_view` (optional bar node mapped into `Widget::Msg`), `surfaces` (popups, strips, screen tools, or desktop layers), `subscriptions` (widget-specific D-Bus/audio/timer subscriptions).
- **Hub Contributions**: `quick_tiles`, `toolbox_entries`, `settings_entries`, `apply_setting`, `on_quick_tile` — enabling `widget-quick-menu` to render Quick Settings, Toolbox, and the 6-tab Settings drawer without importing any sibling widget crate.
- **Overlay & Memo Hints**: `is_overlay_open`, `close_overlay`, `is_opaque_fullscreen`, `affects_bar`.

## Declarative Registration (`register_widgets!`)

In `crates/sina-shell/src/registry.rs`, all 28 widgets are registered in one declarative macro table gated by Cargo features:

```rust
register_widgets! {
    #[cfg(feature = "widget-wallpaper")]      wallpaper:      WallpaperWidget      => Wallpaper,
    #[cfg(feature = "widget-desktop-sprite")] desktop_sprite: DesktopSpriteWidget  => DesktopSprite,
    #[cfg(feature = "widget-workspaces")]     workspaces:     WorkspacesWidget     => Workspaces,
    // ...
}
```

The macro automatically generates `WidgetRegistry`, `WidgetMsg`, and fan-out dispatchers for lifecycle, events, IPC, animations, surfaces, subscriptions, settings, and overlay mutual exclusion. Disabling a widget feature cleanly compiles out the entire crate and its assets.

## Runtime Performance & Memory Design

- **Two-Stage Startup Hydration**: Stage 1 (`init`) renders the 24px bar immediately with minimal memory. Stage 2 (`StartupHydrate`, 150ms later) loads wallpaper, desktop sprite, D-Bus watchers, and preloads XDG sound cues.
- **Zero-Idle Subscriptions**: Heavy subscriptions (FFT audio capture, animation frames, screen-tool pointer/key listeners, and popup-only D-Bus polls) are dynamically enabled only while active.
- **Memoized Bar & Texture Reclamation**: The bar surface is memoized on `(bar_view_epoch, bar_width, caffeine_active, palette_id, font_epoch)`, skipping full rebuilds during non-bar interactions (`affects_bar() == false`). Wallpapers use `AssetRetention::ReclaimAfterPresent` and popups evict decoded sprite/preview RGBA buffers when closed.
- **Single-Pass Atomic Config Persistence**: Config saves serialize the full `TomlDoc` (preserving unknown user sections/keys) and write atomically via temp-file + rename (`fs_util::write_file_atomic`).

## Control Socket & IPC

`sina-shell` binds a Unix control socket named `sina-desktop-widget` via `waywi::Control::socket`. Running `sina-desktop-widget [toggle|open|close] <target>` sends a single-line command to the daemon, which parses it in `crates/sina-shell/src/ipc.rs` and dispatches it through `WidgetRegistry::dispatch_ipc`.

For Hyprland screen sharing, `sina-desktop-widget --share-picker` attempts to delegate the `xdg-desktop-portal-hyprland` request to the running daemon over the control socket so the picker anchors beneath the bar's Privacy pill, falling back to a standalone Wayland window if no daemon is running.
