//! Modular CPU, Memory, GPU, and Network telemetry bar metrics, RAPL power sampling,
//! and live vector graph popup (`widget-telemetry`).

pub mod format;
pub mod graph;
pub mod popup;
pub mod rapl;

use std::sync::Arc;
use std::time::Instant;

use sina_core::config::{MetricWidgetId, TomlDoc};
use sina_core::sounds::SoundCue;
use sina_core::types::BarHoverTarget;
use sina_core::widget::{HostAction, HostEnv, SystemEvent, Widget, WidgetCtx};
use sina_ui::metric::{MetricModuleConfig, metric_module};
use waywi::prelude::*;

pub use crate::graph::{GRAPH_HISTORY_CAP, HistorySeries, TelemetryGraphKind, TelemetryGraphState};
pub use crate::rapl::{
    CpuPowerTracker, RaplDomain, RaplReading, pick_cpu_temperature, read_rapl_reading,
};

/// Popup-internal hover targets owned by the Telemetry graph popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TelemetryPopupHover {
    #[default]
    None,
    Tab(TelemetryGraphKind),
}

/// Messages handled by [`TelemetryWidget`].
#[derive(Debug, Clone)]
pub enum TelemetryMsg {
    BarHover(MetricWidgetId, bool),
    BarPointerDown {
        kind: TelemetryGraphKind,
        ev: PointerEvent,
    },
    PopupHover(TelemetryPopupHover),
    PopupLeave(TelemetryPopupHover),
    SelectKind(TelemetryGraphKind),
    ClosePopup,
    CpuPowerSampled {
        now: Instant,
        reading: Arc<RaplReading>,
    },
}

/// CPU, Memory, GPU, and Network telemetry widget with RAPL power tracking and live graph popup.
#[derive(Debug, Default)]
pub struct TelemetryWidget {
    pub graph: TelemetryGraphState,
    pub cpu_power_tracker: CpuPowerTracker,
    pub cpu_power_watts: Option<f32>,
    pub hovered: TelemetryPopupHover,
}

impl TelemetryWidget {
    /// Returns the active CPU package power estimate in watts (preferring local RAPL samples).
    #[must_use]
    pub fn effective_cpu_power(&self, env: &HostEnv<'_>) -> Option<f32> {
        self.cpu_power_watts.or(env.snapshots.cpu_power_watts)
    }

    /// Returns the most recent locally computed RAPL CPU package power in watts.
    #[must_use]
    pub const fn cpu_power_watts(&self) -> Option<f32> {
        self.cpu_power_watts
    }
}

impl Widget for TelemetryWidget {
    type Msg = TelemetryMsg;

    const ID: &'static str = "telemetry";

    fn init(_doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        Self::default()
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            TelemetryMsg::BarHover(id, entered) => {
                let target = BarHoverTarget::Metric(id);
                if entered {
                    ctx.emit_action(HostAction::SetBarHover(target));
                } else {
                    ctx.emit_action(HostAction::ClearBarHover(target));
                }
            }
            TelemetryMsg::BarPointerDown { kind, ev } => {
                if kind == TelemetryGraphKind::Network && ev.button == Some(MouseButton::Right) {
                    ctx.emit_action(HostAction::RequestWifiPopupOpen);
                } else if ev.button == Some(MouseButton::Left) {
                    if self.graph.is_popup_open() && self.graph.active == kind {
                        self.graph.close();
                        self.hovered = TelemetryPopupHover::None;
                        ctx.play_sound(SoundCue::MenuPopdown);
                    } else {
                        let was_open = self.graph.is_popup_open();
                        ctx.close_other_overlays(Self::ID);
                        let left_x = (ev.position.x.get() - 173.0)
                            .clamp(8.0, (env.viewport.bar_width - 354.0).max(8.0));
                        self.graph.open(kind, left_x);
                        ctx.play_sound(if was_open {
                            SoundCue::TabChanged
                        } else {
                            SoundCue::MenuPopup
                        });
                    }
                }
            }
            TelemetryMsg::PopupHover(target) => {
                self.hovered = target;
            }
            TelemetryMsg::PopupLeave(target) => {
                if self.hovered == target {
                    self.hovered = TelemetryPopupHover::None;
                }
            }
            TelemetryMsg::SelectKind(kind) => {
                if self.graph.active != kind {
                    self.graph.select(kind);
                    ctx.play_sound(SoundCue::TabChanged);
                }
            }
            TelemetryMsg::ClosePopup => {
                self.hovered = TelemetryPopupHover::None;
                if self.graph.is_popup_open() {
                    self.graph.close();
                    ctx.play_sound(SoundCue::MenuPopdown);
                }
            }
            TelemetryMsg::CpuPowerSampled { now, reading } => {
                if let Some(watts) = self.cpu_power_tracker.ingest_reading(now, &reading) {
                    self.cpu_power_watts = Some(watts);
                }
            }
        }
    }

    fn on_system_event(
        &mut self,
        ev: &SystemEvent<'_>,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        match ev {
            SystemEvent::CpuSampled(snap) => {
                let now = snap.timestamp;
                self.graph.record_cpu(snap);
                if let Some(domains) = self.cpu_power_tracker.begin_async_sample() {
                    ctx.spawn_blocking(
                        move || read_rapl_reading(domains),
                        move |reading| TelemetryMsg::CpuPowerSampled {
                            now,
                            reading: Arc::new(reading),
                        },
                    );
                }
            }
            SystemEvent::MemorySampled(snap) => self.graph.record_memory(snap),
            SystemEvent::GpuSampled(snap) => self.graph.record_gpu(snap),
            SystemEvent::NetworkSampled(snap) => self.graph.record_network(snap),
            _ => {}
        }
    }

    fn right_metric(
        &self,
        id: MetricWidgetId,
        env: &HostEnv<'_>,
        fixed_width: Option<f32>,
    ) -> Option<Element<Self::Msg>> {
        let cfg = match id {
            MetricWidgetId::Cpu => MetricModuleConfig {
                key: "mod-cpu",
                metric: format::cpu_metric(env.snapshots, self.effective_cpu_power(env)),
                hovered: env.is_hovered(BarHoverTarget::Metric(MetricWidgetId::Cpu)),
                fixed_width,
                on_hover: Some(TelemetryMsg::BarHover(MetricWidgetId::Cpu, true)),
                on_leave: Some(TelemetryMsg::BarHover(MetricWidgetId::Cpu, false)),
                on_pointer_down: Some(|ev| TelemetryMsg::BarPointerDown {
                    kind: TelemetryGraphKind::Cpu,
                    ev,
                }),
                on_scroll: None,
            },
            MetricWidgetId::Memory => MetricModuleConfig {
                key: "mod-memory",
                metric: format::memory_metric(env.snapshots),
                hovered: env.is_hovered(BarHoverTarget::Metric(MetricWidgetId::Memory)),
                fixed_width,
                on_hover: Some(TelemetryMsg::BarHover(MetricWidgetId::Memory, true)),
                on_leave: Some(TelemetryMsg::BarHover(MetricWidgetId::Memory, false)),
                on_pointer_down: Some(|ev| TelemetryMsg::BarPointerDown {
                    kind: TelemetryGraphKind::Memory,
                    ev,
                }),
                on_scroll: None,
            },
            MetricWidgetId::Network => MetricModuleConfig {
                key: "mod-network",
                metric: format::network_metric(env.snapshots),
                hovered: env.is_hovered(BarHoverTarget::Metric(MetricWidgetId::Network)),
                fixed_width,
                on_hover: Some(TelemetryMsg::BarHover(MetricWidgetId::Network, true)),
                on_leave: Some(TelemetryMsg::BarHover(MetricWidgetId::Network, false)),
                on_pointer_down: Some(|ev| TelemetryMsg::BarPointerDown {
                    kind: TelemetryGraphKind::Network,
                    ev,
                }),
                on_scroll: None,
            },
            MetricWidgetId::Gpu => MetricModuleConfig {
                key: "mod-gpu",
                metric: format::gpu_metric(env.snapshots),
                hovered: env.is_hovered(BarHoverTarget::Metric(MetricWidgetId::Gpu)),
                fixed_width,
                on_hover: Some(TelemetryMsg::BarHover(MetricWidgetId::Gpu, true)),
                on_leave: Some(TelemetryMsg::BarHover(MetricWidgetId::Gpu, false)),
                on_pointer_down: Some(|ev| TelemetryMsg::BarPointerDown {
                    kind: TelemetryGraphKind::Gpu,
                    ev,
                }),
                on_scroll: None,
            },
            _ => return None,
        };
        Some(metric_module(env.palette, env.fonts, cfg))
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if self.graph.is_popup_visible() {
            Surfaces::new().surface(popup::build_telemetry_popup_surface(self, env))
        } else {
            Surfaces::none()
        }
    }

    fn tooltip(&self, target: BarHoverTarget, env: &HostEnv<'_>) -> Option<String> {
        match target {
            BarHoverTarget::Metric(MetricWidgetId::Cpu) => {
                Some(format::cpu_metric(env.snapshots, self.effective_cpu_power(env)).tooltip)
            }
            BarHoverTarget::Metric(MetricWidgetId::Memory) => {
                Some(format::memory_metric(env.snapshots).tooltip)
            }
            BarHoverTarget::Metric(MetricWidgetId::Network) => {
                Some(format::network_metric(env.snapshots).tooltip)
            }
            BarHoverTarget::Metric(MetricWidgetId::Gpu) => {
                Some(format::gpu_metric(env.snapshots).tooltip)
            }
            _ => None,
        }
    }

    fn is_animating(&self) -> bool {
        self.graph.is_animating_popup()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.graph.advance_popup_animation(now);
    }

    fn is_overlay_open(&self) -> bool {
        self.graph.is_popup_open()
    }

    fn close_overlay(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.hovered = TelemetryPopupHover::None;
        self.graph.close();
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        !matches!(
            msg,
            TelemetryMsg::PopupHover(_)
                | TelemetryMsg::PopupLeave(_)
                | TelemetryMsg::SelectKind(_)
                | TelemetryMsg::ClosePopup
        )
    }
}
