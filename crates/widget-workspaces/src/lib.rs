//! Modular launcher logo and Hyprland workspace strip widget.

mod logo;
mod workspaces;

use sina_core::config::TomlDoc;
use sina_core::palette::ThemePalette;
use sina_core::settings::{SettingControl, SettingEntry, SettingValue, SettingsSection};
use sina_core::sounds::SoundCue;
use sina_core::types::{BarHoverTarget, IpcAction, WorkspaceKey, scroll_direction_y};
use sina_core::widget::{AppEvent, HostAction, HostEnv, SystemEvent, Widget, WidgetCtx};
use waywi::compositor::WorkspaceTarget;
use waywi::prelude::*;

pub use logo::LogoTintMode;
pub use workspaces::{
    format_workspace_tooltip, hovered_workspace_tooltip, layout_accent_color, named_workspaces,
    resolve_active_ws_id, special_workspaces, workspace_stable_key,
};

const SETTING_KEY_LOGO_PATH: &str = "bar.logo_path";
const SETTING_KEY_LOGO_TINT: &str = "bar.logo_tint";

/// Local MVU messages handled by [`WorkspacesWidget`].
#[derive(Debug, Clone)]
pub enum WorkspacesMsg {
    Hover(BarHoverTarget),
    Leave(BarHoverTarget),
    HoverAnchorX(f32),
    LogoClick,
    SwitchWorkspace(WorkspaceId),
    SwitchWorkspaceNamed(String),
    SwitchWorkspacePrevious,
    WorkspaceScroll(ScrollEvent),
    ToggleSpecialWorkspace(String),
}

/// Top-bar launcher logo and Hyprland workspace strip widget.
#[derive(Debug)]
pub struct WorkspacesWidget {
    logo_path: String,
    logo_tint: LogoTintMode,
    logo_asset: Option<ImageAsset>,
    logo_error: Option<String>,
    logo_uses_embedded: bool,
}

impl WorkspacesWidget {
    /// Returns the currently configured custom logo path (empty when using the default logo).
    #[must_use]
    pub fn logo_path(&self) -> &str {
        &self.logo_path
    }

    /// Returns any load error encountered while loading `logo_path`.
    #[must_use]
    pub fn logo_error(&self) -> Option<&str> {
        self.logo_error.as_deref()
    }

    /// Renders the clickable far-left launcher logo element so the shell can place exact
    /// Powerline separators between logo, sysinfo, and workspaces.
    pub fn logo_view(&self, env: &HostEnv<'_>) -> Element<WorkspacesMsg> {
        logo::build_logo(self.logo_asset, self.logo_tint, env)
    }

    /// Renders the unified Hyprland workspace strip element (numbered, named, and special).
    pub fn workspaces_view(&self, env: &HostEnv<'_>) -> Element<WorkspacesMsg> {
        workspaces::build_workspaces(env)
    }

    fn reload_logo(&mut self, palette: &ThemePalette, ctx: &mut WidgetCtx<'_, WorkspacesMsg>) {
        if let Some(prev) = self.logo_asset.take() {
            // Evict replaced logo pixels so unused rasterized SVGs do not linger in cache.
            let _ = ctx.bridge_mut().evict_image_pixels(prev);
        }
        let loaded = logo::load_logo_asset(&self.logo_path, palette, ctx);
        self.logo_asset = loaded.asset;
        self.logo_error = loaded.error;
        self.logo_uses_embedded = loaded.uses_embedded;
    }
}

impl Widget for WorkspacesWidget {
    type Msg = WorkspacesMsg;

    const ID: &'static str = "workspaces";

    fn init(doc: &TomlDoc, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let logo_path = doc
            .get_str("bar", "logo_path")
            .unwrap_or("")
            .trim()
            .to_owned();
        let logo_tint = doc
            .get_str("bar", "logo_tint")
            .and_then(LogoTintMode::parse)
            .unwrap_or_default();
        let mut widget = Self {
            logo_path,
            logo_tint,
            logo_asset: None,
            logo_error: None,
            logo_uses_embedded: false,
        };
        widget.reload_logo(env.palette, ctx);
        widget
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            WorkspacesMsg::Hover(target) => {
                ctx.emit_action(HostAction::SetBarHover(target));
            }
            WorkspacesMsg::Leave(target) => {
                ctx.emit_action(HostAction::ClearBarHover(target));
            }
            WorkspacesMsg::HoverAnchorX(x) => {
                ctx.emit_action(HostAction::SetBarHoverAnchorX(x));
            }
            WorkspacesMsg::LogoClick => {
                ctx.emit_action(HostAction::DispatchIpc {
                    target: String::from("drun"),
                    action: IpcAction::Toggle,
                    args: String::new(),
                });
            }
            WorkspacesMsg::SwitchWorkspace(id) => {
                let prev_key = env.snapshots.active_workspace_key();
                let current_key = WorkspaceKey::Numbered(id.get().max(1));
                if let Ok(hc) = ctx.bridge().hyprland() {
                    // Best-effort Hyprland IPC switch; compositor broadcasts WorkspaceV2 on success.
                    let _ = hc.switch_workspace(id);
                }
                if prev_key != current_key {
                    ctx.emit_event(AppEvent::WorkspaceChanged {
                        prev: prev_key,
                        current: current_key,
                    });
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            WorkspacesMsg::SwitchWorkspaceNamed(target) => {
                let prev_key = env.snapshots.active_workspace_key();
                let current_key = WorkspaceKey::Named(target.clone());
                if let Ok(hc) = ctx.bridge().hyprland() {
                    // Best-effort Hyprland named workspace switch; compositor updates active state.
                    let _ = hc.switch_workspace(WorkspaceTarget::Name(&target));
                }
                ctx.emit_event(AppEvent::WorkspaceChanged {
                    prev: prev_key,
                    current: current_key,
                });
                ctx.play_sound(SoundCue::TabChanged);
            }
            WorkspacesMsg::SwitchWorkspacePrevious => {
                let prev_key = env.snapshots.active_workspace_key();
                let next_key = if let Ok(hc) = ctx.bridge().hyprland() {
                    // Best-effort Hyprland switch to previous workspace.
                    let _ = hc.switch_workspace(WorkspaceTarget::Previous);
                    hc.workspaces()
                        .ok()
                        .and_then(|list| focused_workspace_key(&list))
                        .unwrap_or_else(|| WorkspaceKey::Numbered(env.snapshots.prev_ws_id.max(1)))
                } else if env.snapshots.prev_ws_id > 0
                    && env.snapshots.prev_ws_id != env.snapshots.active_ws_id
                {
                    WorkspaceKey::Numbered(env.snapshots.prev_ws_id)
                } else {
                    return;
                };

                if prev_key != next_key {
                    ctx.emit_event(AppEvent::WorkspaceChanged {
                        prev: prev_key,
                        current: next_key,
                    });
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            WorkspacesMsg::WorkspaceScroll(sc) => {
                let dir = scroll_direction_y(sc);
                if dir == 0 {
                    return;
                }
                let step = if dir > 0 { 1 } else { -1 };
                let prev_key = env.snapshots.active_workspace_key();
                let next_key = if let Ok(hc) = ctx.bridge().hyprland() {
                    // Best-effort Hyprland relative workspace switch on scroll.
                    let _ = hc.switch_workspace(WorkspaceTarget::Relative {
                        delta: step,
                        existing_only: true,
                    });
                    hc.workspaces()
                        .ok()
                        .and_then(|list| focused_workspace_key(&list))
                } else {
                    let mut ids: Vec<i32> = env
                        .snapshots
                        .workspaces
                        .iter()
                        .filter(|w| !w.is_special() && !w.is_named() && w.id.get() > 0)
                        .map(|w| w.id.get())
                        .collect();
                    ids.sort_unstable();
                    ids.dedup();
                    if ids.len() > 1
                        && let Some(pos) =
                            ids.iter().position(|&id| id == env.snapshots.active_ws_id)
                    {
                        let next_pos = if step > 0 {
                            (pos + 1) % ids.len()
                        } else {
                            (pos + ids.len() - 1) % ids.len()
                        };
                        Some(WorkspaceKey::Numbered(ids[next_pos]))
                    } else {
                        None
                    }
                };

                if let Some(current_key) = next_key
                    && prev_key != current_key
                {
                    ctx.emit_event(AppEvent::WorkspaceChanged {
                        prev: prev_key,
                        current: current_key,
                    });
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            WorkspacesMsg::ToggleSpecialWorkspace(name) => {
                let prev_key = env.snapshots.active_workspace_key();
                let short = name.strip_prefix("special:").unwrap_or(&name);
                let target = (!short.is_empty()).then_some(short);
                if let Ok(hc) = ctx.bridge().hyprland() {
                    // Best-effort Hyprland special workspace toggle.
                    let _ = hc.toggle_special_workspace(target);
                }
                let current_key = if env.snapshots.active_special.as_deref() == Some(name.as_str())
                {
                    WorkspaceKey::Numbered(env.snapshots.active_ws_id.max(1))
                } else {
                    WorkspaceKey::Special(name)
                };
                ctx.emit_event(AppEvent::WorkspaceChanged {
                    prev: prev_key,
                    current: current_key,
                });
                ctx.play_sound(SoundCue::TabChanged);
            }
        }
    }

    fn on_system_event(
        &mut self,
        ev: &SystemEvent<'_>,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let SystemEvent::Hyprland(hypr_ev) = ev {
            match hypr_ev {
                HyprlandEvent::Bell { .. } => ctx.play_sound(SoundCue::Bell),
                HyprlandEvent::Urgent { .. } => ctx.play_sound(SoundCue::WindowUrgent),
                _ => {}
            }
        }
    }

    fn on_app_event(
        &mut self,
        ev: &AppEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if matches!(ev, AppEvent::PaletteChanged(_)) && self.logo_uses_embedded {
            self.reload_logo(env.palette, ctx);
        }
    }

    fn bar_view(&self, env: &HostEnv<'_>) -> Option<Element<Self::Msg>> {
        Some(self.workspaces_view(env))
    }

    fn tooltip(&self, target: BarHoverTarget, env: &HostEnv<'_>) -> Option<String> {
        hovered_workspace_tooltip(target, env.snapshots)
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![
            SettingEntry::new(
                SettingsSection::Bar,
                "Launcher & Logo",
                SETTING_KEY_LOGO_PATH,
                "Custom Logo",
                SettingControl::TextInput {
                    value: self.logo_path.clone(),
                    placeholder: "Custom logo path",
                    error: self.logo_error.clone(),
                },
            ),
            SettingEntry::new(
                SettingsSection::Bar,
                "Launcher & Logo",
                SETTING_KEY_LOGO_TINT,
                "Logo Tint",
                SettingControl::Dropdown {
                    selected: self.logo_tint.index(),
                    options: LogoTintMode::ALL
                        .iter()
                        .map(|m| m.label().to_owned())
                        .collect(),
                },
            ),
        ]
    }

    fn apply_setting(
        &mut self,
        key: &str,
        value: &SettingValue,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if key == SETTING_KEY_LOGO_TINT {
            if let SettingValue::SelectIndex(idx) = value {
                self.logo_tint = LogoTintMode::from_index(*idx);
                ctx.save_config();
                ctx.play_sound(SoundCue::TabChanged);
                return true;
            }
            return false;
        }
        if key != SETTING_KEY_LOGO_PATH {
            return false;
        }
        match value {
            SettingValue::ApplyText(raw) => {
                self.logo_path = raw.trim().to_owned();
                self.reload_logo(env.palette, ctx);
                ctx.save_config();
                ctx.play_sound(if self.logo_error.is_some() {
                    SoundCue::DialogError
                } else {
                    SoundCue::ToggleOn
                });
                true
            }
            SettingValue::ClearText => {
                self.logo_path.clear();
                self.reload_logo(env.palette, ctx);
                ctx.save_config();
                ctx.play_sound(SoundCue::ToggleOff);
                true
            }
            _ => false,
        }
    }

    fn load_config(
        &mut self,
        doc: &TomlDoc,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        let next = doc
            .get_str("bar", "logo_path")
            .unwrap_or("")
            .trim()
            .to_owned();
        self.logo_tint = doc
            .get_str("bar", "logo_tint")
            .and_then(LogoTintMode::parse)
            .unwrap_or_default();
        if next != self.logo_path {
            self.logo_path = next;
            self.reload_logo(env.palette, ctx);
        }
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        doc.set_str("bar", "logo_path", self.logo_path.as_str());
        doc.set_str("bar", "logo_tint", self.logo_tint.as_str());
    }

    fn reset_config(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.logo_tint = LogoTintMode::default();
        if !self.logo_path.is_empty() || self.logo_error.is_some() {
            self.logo_path.clear();
            self.reload_logo(env.palette, ctx);
        }
    }
}

fn focused_workspace_key(workspaces: &[WorkspaceInfo]) -> Option<WorkspaceKey> {
    if let Some(ws) = workspaces.iter().find(|w| w.is_named() && w.focused) {
        return Some(WorkspaceKey::Named(ws.name.clone()));
    }
    workspaces
        .iter()
        .find(|w| w.focused && !w.is_special() && w.id.get() > 0)
        .map(|w| WorkspaceKey::Numbered(w.id.get()))
}
