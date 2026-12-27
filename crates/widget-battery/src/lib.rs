//! Optional Battery bar metric (`X%` + realtime `W`) with click popup showing
//! a live Watt usage graph over time and conditional `power-profiles-daemon` control.

pub mod config;
pub mod format;
pub mod popup;
pub mod state;

use std::time::Instant;

use sina_core::config::{MetricWidgetId, TomlDoc};
use sina_core::settings::{SettingControl, SettingEntry, SettingValue, SettingsSection};
use sina_core::sounds::SoundCue;
use sina_core::types::{BarHoverTarget, IpcAction, resolve_next};
use sina_core::widget::{HostAction, HostEnv, SystemEvent, Widget, WidgetCtx};
use sina_ui::metric::{MetricModuleConfig, metric_module};
use waywi::dbus::PowerProfileKind;
use waywi::prelude::*;

use crate::config::BatteryConfig;
use crate::format::battery_metric;
use crate::state::{BatteryPopupHover, BatteryUiState};

#[derive(Debug, Clone)]
pub enum BatteryMsg {
    BarHover(bool),
    BarPointerDown(PointerEvent),
    PopupHover(BatteryPopupHover),
    PopupLeave(BatteryPopupHover),
    SelectPowerProfile(PowerProfileKind),
    ClosePopup,
}

#[derive(Debug, Default)]
pub struct BatteryWidget {
    pub config: BatteryConfig,
    pub ui: BatteryUiState,
}

impl BatteryWidget {
    #[must_use]
    pub fn should_display_on_bar(&self, env: &HostEnv<'_>) -> bool {
        if !self.config.enabled {
            return false;
        }
        if self.config.auto_hide_when_absent && env.snapshots.batteries.is_empty() {
            return false;
        }
        true
    }

    fn default_anchor_x(&self, env: &HostEnv<'_>) -> f32 {
        let margin = BarHoverTarget::Metric(MetricWidgetId::Battery)
            .right_margin_hint(env.clock_alt, env.tray_count);
        (env.viewport.bar_width - margin - 24.0).max(8.0)
    }
}

impl Widget for BatteryWidget {
    type Msg = BatteryMsg;

    const ID: &'static str = "battery";

    fn init(doc: &TomlDoc, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) -> Self {
        Self {
            config: BatteryConfig::from_doc(doc),
            ui: BatteryUiState::default(),
        }
    }

    fn update(&mut self, msg: Self::Msg, env: &HostEnv<'_>, ctx: &mut WidgetCtx<'_, Self::Msg>) {
        match msg {
            BatteryMsg::BarHover(entered) => {
                if entered {
                    ctx.emit_action(HostAction::SetBarHover(BarHoverTarget::Metric(
                        MetricWidgetId::Battery,
                    )));
                } else {
                    ctx.emit_action(HostAction::ClearBarHover(BarHoverTarget::Metric(
                        MetricWidgetId::Battery,
                    )));
                }
            }
            BatteryMsg::BarPointerDown(ev) => {
                if ev.button == Some(MouseButton::Left) {
                    if self.ui.popup_open {
                        self.ui.close_popup();
                        ctx.play_sound(SoundCue::MenuPopdown);
                    } else {
                        ctx.close_other_overlays(Self::ID);
                        let anchor_x = if ev.position.x.get() > 1.0 {
                            ev.position.x.get()
                        } else {
                            self.default_anchor_x(env)
                        };
                        self.ui.open_popup(anchor_x);
                        ctx.play_sound(SoundCue::MenuPopup);
                    }
                }
            }
            BatteryMsg::PopupHover(target) => {
                self.ui.hovered = target;
            }
            BatteryMsg::PopupLeave(target) => {
                if self.ui.hovered == target {
                    self.ui.hovered = BatteryPopupHover::None;
                }
            }
            BatteryMsg::SelectPowerProfile(kind) => {
                if let Ok(dbus) = ctx.bridge().dbus() {
                    // Authoritative active profile update arrives via Dbus::power_profiles.
                    let _ = dbus.power_profiles().set_profile(kind);
                }
                ctx.play_sound(SoundCue::ToggleOn);
            }
            BatteryMsg::ClosePopup => {
                if self.ui.popup_open {
                    self.ui.close_popup();
                    ctx.play_sound(SoundCue::MenuPopdown);
                }
            }
        }
    }

    fn on_system_event(
        &mut self,
        ev: &SystemEvent<'_>,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        if let SystemEvent::BatterySampled(batteries) = ev {
            self.ui.history.record(batteries);
        }
    }

    fn on_ipc(
        &mut self,
        target: &str,
        action: IpcAction,
        _args: &str,
        env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        if !matches!(
            target.trim().to_ascii_lowercase().as_str(),
            "battery" | "bat" | "pwr"
        ) {
            return false;
        }
        let next = resolve_next(self.ui.popup_open, action);
        if next != self.ui.popup_open {
            if next {
                ctx.close_other_overlays(Self::ID);
                self.ui.open_popup(self.default_anchor_x(env));
                ctx.play_sound(SoundCue::MenuPopup);
            } else {
                self.ui.close_popup();
                ctx.play_sound(SoundCue::MenuPopdown);
            }
        }
        true
    }

    fn right_metric(
        &self,
        id: MetricWidgetId,
        env: &HostEnv<'_>,
        fixed_width: Option<f32>,
    ) -> Option<Element<Self::Msg>> {
        if id != MetricWidgetId::Battery || !self.should_display_on_bar(env) {
            return None;
        }
        Some(metric_module(
            env.palette,
            env.fonts,
            MetricModuleConfig {
                key: "mod-battery",
                metric: battery_metric(
                    &env.snapshots.batteries,
                    env.snapshots.power_profiles.as_ref(),
                    &self.config,
                ),
                hovered: env.is_hovered(BarHoverTarget::Metric(MetricWidgetId::Battery)),
                fixed_width,
                on_hover: Some(BatteryMsg::BarHover(true)),
                on_leave: Some(BatteryMsg::BarHover(false)),
                on_pointer_down: Some(BatteryMsg::BarPointerDown),
                on_scroll: None,
            },
        ))
    }

    fn surfaces(&self, env: &HostEnv<'_>) -> Surfaces<Self::Msg> {
        if self.ui.is_popup_visible() {
            Surfaces::new().surface(popup::build_battery_popup_surface(self, env))
        } else {
            Surfaces::none()
        }
    }

    fn tooltip(&self, target: BarHoverTarget, env: &HostEnv<'_>) -> Option<String> {
        if target == BarHoverTarget::Metric(MetricWidgetId::Battery)
            && self.should_display_on_bar(env)
        {
            Some(
                battery_metric(
                    &env.snapshots.batteries,
                    env.snapshots.power_profiles.as_ref(),
                    &self.config,
                )
                .tooltip,
            )
        } else {
            None
        }
    }

    fn is_animating(&self) -> bool {
        self.ui.is_animating()
    }

    fn advance_animation(
        &mut self,
        now: Instant,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.ui.advance_animation(now);
    }

    fn is_overlay_open(&self) -> bool {
        self.ui.popup_open
    }

    fn close_overlay(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.ui.close_popup();
    }

    fn affects_bar(&self, msg: &Self::Msg) -> bool {
        !matches!(
            msg,
            BatteryMsg::PopupHover(_)
                | BatteryMsg::PopupLeave(_)
                | BatteryMsg::SelectPowerProfile(_)
        )
    }

    fn settings_entries(&self, _env: &HostEnv<'_>) -> Vec<SettingEntry> {
        vec![
            SettingEntry::new(
                SettingsSection::Power,
                "Battery & Power",
                "battery.enabled",
                "Battery Widget",
                SettingControl::Toggle(self.config.enabled),
            ),
            SettingEntry::new(
                SettingsSection::Power,
                "Battery & Power",
                "battery.auto_hide_when_absent",
                "Auto-Hide on Desktop",
                SettingControl::Toggle(self.config.auto_hide_when_absent),
            ),
            SettingEntry::new(
                SettingsSection::Power,
                "Battery & Power",
                "battery.poll_interval_secs",
                "Battery Poll",
                SettingControl::Stepper {
                    value: i64::from(self.config.poll_interval_secs),
                    min: 1,
                    max: 30,
                    step: 1,
                    suffix: "s",
                },
            ),
            SettingEntry::new(
                SettingsSection::Power,
                "Battery & Power",
                "battery.low_threshold_pct",
                "Low Warning",
                SettingControl::Stepper {
                    value: i64::from(self.config.low_threshold_pct),
                    min: 5,
                    max: 45,
                    step: 5,
                    suffix: "%",
                },
            ),
        ]
    }

    fn apply_setting(
        &mut self,
        key: &str,
        value: &SettingValue,
        _env: &HostEnv<'_>,
        ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) -> bool {
        match (key, value) {
            ("battery.enabled", SettingValue::Toggle) => {
                self.config.enabled = !self.config.enabled;
                if !self.config.enabled {
                    self.ui.close_popup();
                }
                ctx.save_config();
                ctx.play_sound(if self.config.enabled {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("battery.auto_hide_when_absent", SettingValue::Toggle) => {
                self.config.auto_hide_when_absent = !self.config.auto_hide_when_absent;
                ctx.save_config();
                ctx.play_sound(if self.config.auto_hide_when_absent {
                    SoundCue::ToggleOn
                } else {
                    SoundCue::ToggleOff
                });
                true
            }
            ("battery.poll_interval_secs", SettingValue::Step(delta)) => {
                let next = (i32::from(self.config.poll_interval_secs) + delta).clamp(1, 30) as u16;
                if next != self.config.poll_interval_secs {
                    self.config.poll_interval_secs = next;
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            ("battery.low_threshold_pct", SettingValue::Step(delta)) => {
                let next =
                    (i32::from(self.config.low_threshold_pct) + delta * 5).clamp(5, 45) as u8;
                if next != self.config.low_threshold_pct {
                    self.config.low_threshold_pct = next;
                    if self.config.critical_threshold_pct >= next {
                        self.config.critical_threshold_pct = next.saturating_sub(5).max(3);
                    }
                    ctx.save_config();
                    ctx.play_sound(SoundCue::TabChanged);
                }
                true
            }
            _ => false,
        }
    }

    fn load_config(
        &mut self,
        doc: &TomlDoc,
        _env: &HostEnv<'_>,
        _ctx: &mut WidgetCtx<'_, Self::Msg>,
    ) {
        self.config = BatteryConfig::from_doc(doc);
    }

    fn write_config(&self, doc: &mut TomlDoc) {
        self.config.write_to_doc(doc);
    }

    fn reset_config(&mut self, _env: &HostEnv<'_>, _ctx: &mut WidgetCtx<'_, Self::Msg>) {
        self.config = BatteryConfig::default();
    }
}

#[cfg(test)]
mod tests {
    use waywi::system::hardware::{BatteryInfo, PowerStatus};

    use super::*;

    fn sample_battery(pct: u8, power_uw: u64, status: PowerStatus) -> BatteryInfo {
        let mut info = BatteryInfo::default();
        info.name = String::from("BAT0");
        info.status = status;
        info.capacity_percent = Some(pct);
        info.power_now_uw = Some(power_uw);
        info.energy_now_uwh = Some(u64::from(pct) * 500_000);
        info.energy_full_uwh = Some(50_000_000);
        info.energy_full_design_uwh = Some(55_000_000);
        info.voltage_now_uv = Some(11_400_000);
        info.cycle_count = Some(42);
        info
    }

    #[test]
    fn formats_bar_metric_with_percent_and_realtime_watts() {
        let cfg = BatteryConfig::default();
        let bat = sample_battery(72, 12_400_000, PowerStatus::Discharging);
        let m = battery_metric(&[bat], None, &cfg);
        assert_eq!(m.lines.len(), 2);
        assert_eq!(m.lines[0].text, "72%");
        assert_eq!(m.lines[1].text, "12.4W");
        assert!(m.tooltip.contains("72%"));
        assert!(m.tooltip.contains("12.4W"));
        assert!(m.tooltip.contains("42 cycles"));

        let charging = sample_battery(80, 24_600_000, PowerStatus::Charging);
        let mc = battery_metric(&[charging], None, &cfg);
        assert_eq!(mc.lines[0].text, "80%");
        assert_eq!(mc.lines[1].text, "+24.6W");
    }

    #[test]
    fn history_ring_buffer_tracks_chronological_watts_and_stats() {
        let mut hist = crate::state::BatteryPowerHistory::default();
        for i in 1..=100 {
            hist.push_sample(i as f32, false);
        }
        let mut buf = [0.0_f32; crate::state::BATTERY_HISTORY_CAP];
        let n = hist.copy_chronological_watts(&mut buf);
        assert_eq!(n, crate::state::BATTERY_HISTORY_CAP);
        assert_eq!(buf[0], 11.0);
        assert_eq!(buf[n - 1], 100.0);
        let series = hist.chronological_watts();
        assert_eq!(series.as_slice(), &buf[..n]);
        let (now, avg, peak) = hist.stats();
        assert!((now - 100.0).abs() < 0.01);
        assert!((peak - 100.0).abs() < 0.01);
        assert!(avg > 50.0 && avg < 60.0);
    }

    #[test]
    fn battery_config_round_trips_toml_doc() {
        let cfg = BatteryConfig {
            enabled: false,
            auto_hide_when_absent: false,
            poll_interval_secs: 5,
            low_threshold_pct: 25,
            critical_threshold_pct: 12,
        };

        let mut doc = TomlDoc::new();
        cfg.write_to_doc(&mut doc);
        let parsed = BatteryConfig::from_doc(&doc);
        assert_eq!(parsed, cfg);
    }
}
