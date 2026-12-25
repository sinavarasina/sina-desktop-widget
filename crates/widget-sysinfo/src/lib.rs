//! Modular two-line rotating system metadata and runtime telemetry widget.

mod state;
mod view;

use std::time::Instant;

use sina_core::config::TomlDoc;
use sina_core::types::BarHoverTarget;
use sina_core::widget::{HostAction, HostEnv, SystemEvent, Widget, WidgetCtx};
use waywi::prelude::*;
use waywi::system::os::{read_hostname, read_os_info, read_uptime};

pub use state::{SysInfoState, format_uptime_compact};

/// Local MVU messages handled by [`SysInfoWidget`].
#[derive(Debug, Clone)]
pub enum SysInfoMsg {
    Hover,
    Leave,
    HoverAnchorX(f32),
}

/// Top-bar rotating system info pill widget.
#[derive(Debug)]
pub struct SysInfoWidget {
    state: SysInfoState,
}

impl SysInfoWidget {
    /// Returns a read-only view of the underlying system info state.
    #[must_use]
    pub const fn state(&self) -> &SysInfoState {
        &self.state
    }
}

impl Widget for SysInfoWidget {
    type Msg = SysInfoMsg;

    const ID: &'static str = "sysinfo";

    fn init(_doc: &TomlDoc, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        let hypr_version = env.snapshots.hypr_version.clone().or_else(|| {
            ctx.bridge()
                .hyprland()
                .ok()
                .and_then(|hc| hc.version().ok())
        });
        let uptime = env.snapshots.uptime.or_else(|| read_uptime().ok());
        Self {
            state: SysInfoState::from_waywi(
                read_os_info().ok(),
                read_hostname().ok(),
                hypr_version,
                uptime,
            ),
        }
    }

    fn update(&mut self, msg: Self::Msg, _env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            SysInfoMsg::Hover => {
                ctx.emit_action(HostAction::SetBarHover(BarHoverTarget::SysInfo));
            }
            SysInfoMsg::Leave => {
                ctx.emit_action(HostAction::ClearBarHover(BarHoverTarget::SysInfo));
            }
            SysInfoMsg::HoverAnchorX(x) => {
                ctx.emit_action(HostAction::SetBarHoverAnchorX(x));
            }
        }
    }

    fn on_system_event(
        &mut self,
        ev: &SystemEvent<'_>,
        env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        match ev {
            SystemEvent::UptimeSampled(snap) => {
                self.state.uptime = Some(**snap);
            }
            SystemEvent::TimeTick(_) => {
                if self.state.hypr_version.is_none() && env.snapshots.hypr_version.is_some() {
                    self.state.hypr_version = env.snapshots.hypr_version.clone();
                }
                if self.state.uptime.is_none() && env.snapshots.uptime.is_some() {
                    self.state.uptime = env.snapshots.uptime;
                }
                self.state
                    .tick_second(env.snapshots.cpu.as_ref(), env.snapshots.memory.as_ref());
            }
            _ => {}
        }
    }

    fn bar_view(&self, env: &HostEnv<'_>) -> Option<Element<Self::Msg>> {
        Some(view::build_sysinfo(&self.state, env))
    }

    fn tooltip(&self, target: BarHoverTarget, env: &HostEnv<'_>) -> Option<String> {
        if target == BarHoverTarget::SysInfo {
            Some(
                self.state
                    .tooltip(env.snapshots.cpu.as_ref(), env.snapshots.memory.as_ref()),
            )
        } else {
            None
        }
    }

    fn is_animating(&self) -> bool {
        self.state.is_animating()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.state.advance_animation(
            now,
            env.snapshots.cpu.as_ref(),
            env.snapshots.memory.as_ref(),
        );
    }
}
