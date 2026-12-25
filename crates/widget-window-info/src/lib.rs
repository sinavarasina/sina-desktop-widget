//! Modular active window title scroller, category/metadata reel, and foreground booster widget.

mod booster;
mod scroller;
mod view;
mod window_info;

use std::time::{Duration, Instant};

use sina_core::config::TomlDoc;
use sina_core::palette::PaletteRole;
use sina_core::settings::{
    QuickSettingTile, SettingControl, SettingEntry, SettingValue, SettingsSection,
};
use sina_core::sounds::SoundCue;
use sina_core::types::BarHoverTarget;
use sina_core::widget::{AppEvent, HostAction, HostEnv, SystemEvent, Widget, WidgetCtx};
use sina_ui::separators::{SepShape, separator};
use sina_ui::theme::BAR_HEIGHT;
use waywi::compositor::hyprland::ClientInfo;
use waywi::prelude::*;

pub use booster::{
    ActiveBoost, DmemRegion, ForegroundBooster, build_set_unit_properties_args,
    is_boostable_cgroup, parse_dmem_capacity, resolve_unit_cgroup_path,
};
pub use scroller::WindowScroller;
pub use window_info::{WindowInfoState, resolve_window_category};

const SETTING_KEY_FOREGROUND_BOOSTER: &str = "general.foreground_booster";

/// Local MVU messages handled by [`WindowInfoWidget`].
#[derive(Debug, Clone)]
pub enum WindowInfoMsg {
    ScrollTick,
    Hover(BarHoverTarget),
    Leave(BarHoverTarget),
    HoverAnchorX(f32),
}

/// Top-bar active window marquee scroller, category/metadata reel, and foreground app booster.
#[derive(Debug)]
pub struct WindowInfoWidget {
    scroller: WindowScroller,
    window_info: WindowInfoState,
    booster: ForegroundBooster,
    foreground_booster: bool,
}

impl WindowInfoWidget {
    /// Renders the active window title marquee element.
    pub fn scroll_view(&self, env: &HostEnv<'_>) -> Element<WindowInfoMsg> {
        view::build_window_scroll(&self.scroller, env)
    }

    /// Renders the slanted window category and rotating metadata element.
    pub fn info_view(&self, env: &HostEnv<'_>) -> Element<WindowInfoMsg> {
        view::build_window_info(&self.window_info, &self.booster, env)
    }

    /// Read-only access to the active window title scroller state.
    #[must_use]
    pub const fn scroller(&self) -> &WindowScroller {
        &self.scroller
    }

    /// Read-only access to the active window metadata and category state.
    #[must_use]
    pub const fn window_info(&self) -> &WindowInfoState {
        &self.window_info
    }

    /// Read-only access to the foreground booster state.
    #[must_use]
    pub const fn booster(&self) -> &ForegroundBooster {
        &self.booster
    }

    /// Whether foreground app boosting (`dmem.low` + systemd `CPUWeight`/`MemoryLow`) is enabled.
    #[must_use]
    pub const fn foreground_booster_enabled(&self) -> bool {
        self.foreground_booster
    }

    fn sync_active_client(
        &mut self,
        next: Option<ClientInfo>,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, WindowInfoMsg>,
    ) {
        if let Some(client) = next {
            self.scroller
                .set_window(client.class.clone(), client.title.clone());
            if client.content_type.is_none() && !env.snapshots.desktop_entries_loaded {
                ctx.emit_action(HostAction::RequestDesktopEntries);
            }
            self.window_info
                .set_client(Some(client), &env.snapshots.desktop_entries);
            if self.foreground_booster {
                self.booster.on_focus_change(
                    self.window_info.cgroup.as_ref(),
                    env.snapshots.memory.as_ref(),
                    ctx.bridge(),
                );
            } else {
                self.booster.clear_active(ctx.bridge());
            }
        } else {
            self.scroller.set_window(String::new(), String::new());
            self.window_info
                .set_client(None, &env.snapshots.desktop_entries);
            self.booster.clear_active(ctx.bridge());
        }
    }

    fn refresh_active_client_from_hyprland(
        &mut self,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, WindowInfoMsg>,
    ) {
        let Ok(hc) = ctx.bridge().hyprland() else {
            return;
        };
        let Ok(active) = hc.active_client() else {
            return;
        };
        self.sync_active_client(active, env, ctx);
    }
}

impl Widget for WindowInfoWidget {
    type Msg = WindowInfoMsg;

    const ID: &'static str = "window_info";

    fn init(doc: &TomlDoc, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let foreground_booster = doc
            .get_bool("general", "foreground_booster")
            .unwrap_or(true);
        let mut scroller = WindowScroller::default();
        let mut window_info = WindowInfoState::default();

        let initial_client = env.snapshots.active_client.clone().or_else(|| {
            ctx.bridge()
                .hyprland()
                .ok()
                .and_then(|hc| hc.active_client().ok().flatten())
        });
        if let Some(client) = initial_client {
            scroller.set_window(client.class.clone(), client.title.clone());
            // Defer desktop-entry scan and foreground booster application to `on_hydrate`.
            window_info.set_client(Some(client), &env.snapshots.desktop_entries);
        }

        Self {
            scroller,
            window_info,
            booster: ForegroundBooster::default(),
            foreground_booster,
        }
    }

    fn update(&mut self, msg: Self::Msg, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            WindowInfoMsg::ScrollTick => self.scroller.advance(),
            WindowInfoMsg::Hover(target) => {
                ctx.emit_action(HostAction::SetBarHover(target));
            }
            WindowInfoMsg::Leave(target) => {
                ctx.emit_action(HostAction::ClearBarHover(target));
            }
            WindowInfoMsg::HoverAnchorX(x) => {
                ctx.emit_action(HostAction::SetBarHoverAnchorX(x));
            }
        }
    }

    fn on_hydrate(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        if self.window_info.client.is_none() && env.snapshots.active_client.is_some() {
            self.sync_active_client(env.snapshots.active_client.clone(), env, ctx);
        }
        if self
            .window_info
            .client
            .as_ref()
            .is_some_and(|c| c.content_type.is_none())
        {
            if !env.snapshots.desktop_entries_loaded {
                ctx.emit_action(HostAction::RequestDesktopEntries);
            } else {
                self.window_info
                    .refresh_category(&env.snapshots.desktop_entries);
            }
        }
        if self.foreground_booster {
            self.booster.on_focus_change(
                self.window_info.cgroup.as_ref(),
                env.snapshots.memory.as_ref(),
                ctx.bridge(),
            );
        }
    }

    fn on_system_event(
        &mut self,
        ev: &SystemEvent<'_>,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        match ev {
            SystemEvent::TimeTick(_) => {
                self.window_info.tick_second(self.booster.short_badge());
            }
            SystemEvent::Hyprland(hypr_ev) => match hypr_ev {
                HyprlandEvent::ActiveWindow { class, title } => {
                    self.scroller.set_window(class.clone(), title.clone());
                    self.refresh_active_client_from_hyprland(env, ctx);
                }
                HyprlandEvent::ActiveWindowV2 { .. }
                | HyprlandEvent::WindowTitle { .. }
                | HyprlandEvent::OpenWindow { .. }
                | HyprlandEvent::CloseWindow { .. }
                | HyprlandEvent::MoveWindowV2 { .. }
                | HyprlandEvent::Fullscreen(_)
                | HyprlandEvent::WorkspaceV2 { .. }
                | HyprlandEvent::FocusedMonitorV2 { .. } => {
                    self.refresh_active_client_from_hyprland(env, ctx);
                }
                HyprlandEvent::WindowTitleV2 { address, title } => {
                    self.window_info.update_title(address, title);
                    if let Some(c) = &self.window_info.client {
                        self.scroller.set_window(c.class.clone(), c.title.clone());
                    } else {
                        self.refresh_active_client_from_hyprland(env, ctx);
                    }
                }
                HyprlandEvent::ChangeFloatingMode { address, floating } => {
                    self.window_info.update_floating(address, *floating);
                }
                HyprlandEvent::Pin { address, pinned } => {
                    self.window_info.update_pinned(address, *pinned);
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn on_app_event(
        &mut self,
        ev: &AppEvent,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        match ev {
            AppEvent::ActiveClientChanged => {
                self.sync_active_client(env.snapshots.active_client.clone(), env, ctx);
            }
            AppEvent::DesktopEntriesLoaded => {
                self.window_info
                    .refresh_category(&env.snapshots.desktop_entries);
            }
            _ => {}
        }
    }

    fn subscriptions(&self, env: &HostEnv<'_>) -> Subscriptions<Self::Msg> {
        Subscriptions::new().when(!env.bar_occluded && self.scroller.needs_scroll(), |s| {
            s.with(Timer::every(
                "window-scroll-tick",
                Duration::from_millis(180),
                WindowInfoMsg::ScrollTick,
            ))
        })
    }

    fn bar_view(&self, env: &HostEnv<'_>) -> Option<Element<Self::Msg>> {
        Some(
            row()
                .key("mod-window-info-group")
                .size((Length::Auto, px(BAR_HEIGHT)))
                .align(Align::Center)
                .child(self.scroll_view(env))
                .apply(|r| {
                    if env.viewport.layout.show_window_category {
                        r.child(self.info_view(env))
                    } else {
                        r.child(separator(
                            "sep-l-7-compact",
                            SepShape::SlashR,
                            env.palette.crust,
                            Color::TRANSPARENT,
                        ))
                    }
                })
                .into(),
        )
    }

    fn tooltip(&self, target: BarHoverTarget, _env: &HostEnv<'_>) -> Option<String> {
        if target == BarHoverTarget::WindowInfo {
            Some(
                self.window_info
                    .tooltip(self.booster.tooltip_line(self.window_info.cgroup.as_ref())),
            )
        } else {
            None
        }
    }

    fn is_animating(&self) -> bool {
        self.window_info.is_animating()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.window_info
            .advance_animation(now, self.booster.short_badge());
    }

    fn quick_settings_tiles(&self, _env: &HostEnv<'_>) -> Vec<QuickSettingTile> {
        vec![QuickSettingTile {
            id: "booster",
            icon: "\u{f135}",
            title: "Booster",
            status: String::from(if self.foreground_booster {
                "Active"
            } else {
                "Off"
            }),
            active: self.foreground_booster,
            accent: PaletteRole::Teal,
            has_secondary_action: false,
        }]
    }

    fn on_quick_tile(
        &mut self,
        tile_id: &str,
        _button: MouseButton,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if tile_id != "booster" {
            return false;
        }
        self.apply_setting(
            SETTING_KEY_FOREGROUND_BOOSTER,
            &SettingValue::Toggle,
            env,
            ctx,
        )
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![SettingEntry::new(
            SettingsSection::General,
            "Behavior",
            SETTING_KEY_FOREGROUND_BOOSTER,
            "Foreground Booster",
            SettingControl::Toggle(self.foreground_booster),
        )]
    }

    fn apply_setting(
        &mut self,
        key: &str,
        value: &SettingValue,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if key != SETTING_KEY_FOREGROUND_BOOSTER || !matches!(value, SettingValue::Toggle) {
            return false;
        }
        self.foreground_booster = !self.foreground_booster;
        if self.foreground_booster {
            self.booster.on_focus_change(
                self.window_info.cgroup.as_ref(),
                env.snapshots.memory.as_ref(),
                ctx.bridge(),
            );
        } else {
            self.booster.clear_active(ctx.bridge());
        }
        ctx.save_config();
        ctx.play_sound(if self.foreground_booster {
            SoundCue::ToggleOn
        } else {
            SoundCue::ToggleOff
        });
        true
    }

    fn load_config(
        &mut self,
        doc: &TomlDoc,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        let next = doc
            .get_bool("general", "foreground_booster")
            .unwrap_or(true);
        if next != self.foreground_booster {
            self.foreground_booster = next;
            if next {
                self.booster.on_focus_change(
                    self.window_info.cgroup.as_ref(),
                    env.snapshots.memory.as_ref(),
                    ctx.bridge(),
                );
            } else {
                self.booster.clear_active(ctx.bridge());
            }
        }
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        doc.set_bool("general", "foreground_booster", self.foreground_booster);
    }

    fn reset_config(&mut self, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        if !self.foreground_booster {
            self.foreground_booster = true;
            self.booster.on_focus_change(
                self.window_info.cgroup.as_ref(),
                env.snapshots.memory.as_ref(),
                ctx.bridge(),
            );
        }
    }
}
