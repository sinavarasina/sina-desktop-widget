# Creating a Widget

Because every widget in `sina-desktop-widget` is an isolated Cargo workspace crate implementing `sina_core::widget::Widget`, adding a new widget takes four clean steps and requires zero changes to any sibling widget crate.

## Step 1: Create the Crate

Create a new directory under `crates/widget-<name>/`:

```text
crates/widget-example/
├── Cargo.toml
└── src/
    └── lib.rs
```

`crates/widget-example/Cargo.toml`:

```toml
[package]
name = "widget-example"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
description = "Example modular desktop widget"

[lints]
workspace = true

[dependencies]
sina-core.workspace = true
sina-ui.workspace = true
waywi.workspace = true
```

Add the crate to `[workspace.dependencies]` in the root `Cargo.toml`:

```toml
widget-example = { path = "crates/widget-example" }
```

## Step 2: Implement `sina_core::widget::Widget`

Keep module files flat (e.g. `src/state.rs`, `src/view.rs`, `src/config.rs` — avoid `mod.rs`), read colors from `env.palette`, and route cross-widget effects through `WidgetCtx`:

```rust
use sina_core::config::TomlDoc;
use sina_core::palette::PaletteRole;
use sina_core::settings::{SettingControl, SettingEntry, SettingValue, SettingsSection};
use sina_core::types::IpcAction;
use sina_core::widget::{HostEnv, Widget, WidgetCtx};
use waywi::prelude::*;

#[derive(Debug, Clone)]
pub enum ExampleMsg {
    Toggle,
}

#[derive(Debug, Default)]
pub struct ExampleWidget {
    enabled: bool,
}

impl Widget for ExampleWidget {
    const ID: &'static str = "example";
    type Msg = ExampleMsg;

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        Self {
            enabled: doc.get_bool("example", "enabled").unwrap_or(true),
        }
    }

    fn reload_config(
        &mut self,
        doc: &TomlDoc,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.enabled = doc.get_bool("example", "enabled").unwrap_or(true);
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        doc.set_bool("example", "enabled", self.enabled);
    }

    fn update(
        &mut self,
        msg: Self::Msg,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        match msg {
            ExampleMsg::Toggle => {
                self.enabled = !self.enabled;
                ctx.save_config();
            }
        }
    }

    fn on_ipc(
        &mut self,
        target: &str,
        action: IpcAction,
        _args: &str,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if target != "example" {
            return false;
        }
        self.enabled = sina_core::types::resolve_next(self.enabled, action);
        ctx.save_config();
        true
    }

    fn bar_view(&self, env: &HostEnv<'_>) -> Option<Node<Self::Msg>> {
        if !self.enabled {
            return None;
        }
        let accent = env.palette.role(PaletteRole::AccentPrimary);
        Some(
            button(
                text("EX")
                    .font(env.fonts.mono())
                    .size(px(11.0))
                    .color(accent),
            )
            .on_click(ExampleMsg::Toggle)
            .into(),
        )
    }

    fn settings_entries(&self, _env: &HostEnv<'_>, out: &mut Vec<SettingEntry>) {
        out.push(SettingEntry::new(
            SettingsSection::Tools,
            "Example",
            "example.enabled",
            "Enable Example Pill",
            SettingControl::Toggle(self.enabled),
        ));
    }

    fn apply_setting(
        &mut self,
        key: &str,
        value: &SettingValue,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if key == "example.enabled" && matches!(value, SettingValue::Toggle) {
            self.enabled = !self.enabled;
            ctx.save_config();
            return true;
        }
        false
    }
}
```

## Step 3: Register in `sina-shell`

1. Add an optional dependency and Cargo feature in `crates/sina-shell/Cargo.toml`:

   ```toml
   [features]
   core-widgets = [ ..., "widget-example" ]
   widget-example = ["dep:widget-example"]

   [dependencies]
   widget-example = { workspace = true, optional = true }
   ```

2. Add one line to `register_widgets!` in `crates/sina-shell/src/registry.rs`:

   ```rust
   #[cfg(feature = "widget-example")]
   example: widget_example::ExampleWidget => Example,
   ```

3. If the widget renders on the top bar, mount `state.widgets.example.bar_view(env)` in `crates/sina-shell/src/bar.rs` using `node.map(|m| ShellMsg::Widget(WidgetMsg::Example(Box::new(m))))`.
4. If the widget exposes IPC commands, document the target in `CLI_HELP_TEXT` inside `crates/sina-shell/src/ipc.rs`.

## Step 4: Verify

```bash
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo check -p sina-shell --no-default-features --features "widget-example"
cargo test -p widget-example -- --test-threads=1
cargo test -p sina-shell --test integration --all-features -- --test-threads=1
```

## Widget Design Guidelines

- **Zero sibling imports**: Widgets may only depend on `sina-core`, `sina-ui`, and `waywi`. Communicate with other widgets via `HostAction` and `AppEvent`.
- **Theme-driven colors**: Never hardcode Catppuccin hex values; always derive colors from `env.palette` so all 8 color palettes (including `Monotone`) work seamlessly.
- **Zero-idle subscriptions**: Gate timers, audio capture, and D-Bus listeners with `.when(...)` so closed popups consume zero CPU.
- **Reclaim large textures**: Evict or unload temporary decoded image assets when closing popups or overlays.
- **Optional heavy assets**: If a widget embeds large binaries (`include_bytes!`), gate them behind an additive Cargo feature and support a runtime file path override via `config.toml`.
