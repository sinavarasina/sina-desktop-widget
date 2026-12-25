//! Bar metric and hover tooltip formatting for battery percentage, realtime Watt draw,
//! estimated time remaining, battery health, and active Power Profile.

use sina_core::types::{MetricLine, ModuleMetric};
use waywi::dbus::{PowerProfileKind, PowerProfileSnapshot};
use waywi::system::hardware::{BatteryInfo, PowerStatus, summarize_batteries};

use crate::config::BatteryConfig;

/// Returns a Nerd Font battery icon matching charge percentage and charging state.
#[must_use]
pub const fn battery_icon(pct: Option<u8>, status: PowerStatus) -> &'static str {
    if matches!(status, PowerStatus::Charging) {
        return "\u{f0e7}";
    }
    match pct {
        Some(90..=100) => "\u{f240}",
        Some(65..=89) => "\u{f241}",
        Some(35..=64) => "\u{f242}",
        Some(15..=34) => "\u{f243}",
        _ => "\u{f244}",
    }
}

#[must_use]
pub const fn status_label(status: PowerStatus) -> &'static str {
    match status {
        PowerStatus::Charging => "Charging",
        PowerStatus::Discharging => "Discharging",
        PowerStatus::Full => "Full",
        PowerStatus::NotCharging => "AC Connected",
        PowerStatus::Unknown => "Unknown",
    }
}

#[must_use]
pub fn format_watts(watts: f32, status: PowerStatus) -> String {
    let w = watts.max(0.0);
    let prefix = if status == PowerStatus::Charging && w >= 0.05 {
        "+"
    } else {
        ""
    };
    if w >= 100.0 {
        format!("{prefix}{w:.0}W")
    } else {
        format!("{prefix}{w:.1}W")
    }
}

#[must_use]
pub fn format_duration_hm(secs: u64) -> String {
    let total_mins = secs / 60;
    let h = total_mins / 60;
    let m = total_mins % 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else {
        format!("{m}m")
    }
}

#[must_use]
pub fn profile_label(kind: &PowerProfileKind) -> &str {
    match kind {
        PowerProfileKind::PowerSaver => "Power Saver",
        PowerProfileKind::Balanced => "Balanced",
        PowerProfileKind::Performance => "Performance",
        PowerProfileKind::Custom(s) => s.as_str(),
    }
}

/// Builds the 2-line top-bar metric (`BAT:X%` on top, realtime `W` underneath) and hover tooltip.
#[must_use]
pub fn battery_metric(
    batteries: &[BatteryInfo],
    power_profiles: Option<&PowerProfileSnapshot>,
    cfg: &BatteryConfig,
) -> ModuleMetric {
    if batteries.is_empty() {
        return ModuleMetric {
            lines: vec![
                MetricLine::new("\u{f1e6}", "BAT:--"),
                MetricLine::new("\u{f0e7}", "AC"),
            ],
            tooltip: String::from("No battery detected (AC power)"),
            inactive: true,
        };
    }

    let summary = summarize_batteries(batteries);
    let pct_str = summary
        .capacity_percent
        .map_or_else(|| String::from("--"), |p| format!("{p}%"));
    let watts = summary
        .total_power_now_uw
        .map_or(0.0, |uw| (uw as f64 / 1_000_000.0) as f32);

    let line1 = MetricLine::new(
        battery_icon(summary.capacity_percent, summary.status),
        format!("BAT:{pct_str}"),
    );
    let line2_text = if summary.total_power_now_uw.is_some() {
        format_watts(watts, summary.status)
    } else if summary.status == PowerStatus::Full || summary.status == PowerStatus::NotCharging {
        String::from("AC")
    } else {
        String::from("--W")
    };
    let line2 = MetricLine::new("\u{f0e7}", line2_text);

    let mut tip = Vec::with_capacity(6);
    tip.push(format!(
        "Battery: {pct_str} ({})",
        status_label(summary.status)
    ));
    if summary.total_power_now_uw.is_some() {
        tip.push(format!("Power: {}", format_watts(watts, summary.status)));
    }
    if let (Some(now_uwh), Some(full_uwh)) =
        (summary.total_energy_now_uwh, summary.total_energy_full_uwh)
    {
        let now_wh = now_uwh as f64 / 1_000_000.0;
        let full_wh = full_uwh as f64 / 1_000_000.0;
        tip.push(format!("Energy: {now_wh:.1} / {full_wh:.1} Wh"));
    }
    if let Some(secs) = summary.estimated_time_to_empty_secs {
        tip.push(format!("Remaining: {} left", format_duration_hm(secs)));
    } else if let Some(secs) = summary.estimated_time_to_full_secs {
        tip.push(format!("Until full: {}", format_duration_hm(secs)));
    }
    if let Some(first) = batteries.first()
        && let Some(health) = first.health_percent()
    {
        let cycles = first
            .cycle_count
            .map_or_else(String::new, |c| format!(" · {c} cycles"));
        tip.push(format!("Health: {health:.0}%{cycles}"));
    }
    if let Some(pp) = power_profiles
        && !pp.profiles.is_empty()
    {
        tip.push(format!("Profile: {}", profile_label(&pp.active_profile)));
    }
    if let Some(pct) = summary.capacity_percent
        && summary.status == PowerStatus::Discharging
        && pct <= cfg.low_threshold_pct
    {
        let level = if pct <= cfg.critical_threshold_pct {
            "Critical battery level!"
        } else {
            "Low battery"
        };
        tip.push(String::from(level));
    }

    ModuleMetric {
        lines: vec![line1, line2],
        tooltip: tip.join("\n"),
        inactive: false,
    }
}
